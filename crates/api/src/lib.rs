//! The HTTP API, which also serves the web page.

mod adherence;
mod cardio;
mod coverage;
mod database;
mod emerging;
mod exercises;
mod heaviness;
mod logs;
mod mobility;
mod one_rep_maxes;
mod programs;
mod regular_sets;
mod review;
mod settings;
mod top_sets;

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;
use workout_core::{
    Position, Program, ProgramGoal, ProgramRequest, RequestError, generate_program,
};

pub use adherence::{Adherence, LiftAdherence, OffTarget, WorkDone};
pub use cardio::{CardioError, CardioLog, Effort, MAX_DISTANCE_KM, MAX_MINUTES, NewCardioLog};
pub use coverage::{ProgramCoverage, WeeksCoverage};
pub use database::Database;
pub use emerging::{LiftProgress, LiftWeek, NewWeek, NextWeek, Progress, Suggestion, WeekError};
pub use exercises::{AddError, Exercise, NewExercise, NewMuscles, SEARCH_LIMIT};
pub use heaviness::{LiftHeaviness, WorkoutInol};
pub use logs::{LogError, MAX_SETS, MAX_WEIGHT_KG};
pub use mobility::{MobilityLog, NewMobilityLog, PositionDrills, position_drills};
pub use one_rep_maxes::{EstimatedOneRepMax, NewOneRepMax, OneRepMax, OneRepMaxError};
pub use programs::{NewProgram, ProgramSummary, Rename, SaveError, SavedProgram};
pub use regular_sets::{NewRegularSetLog, RegularSetLog};
pub use review::ProgramReview;
pub use settings::{Settings, SettingsChange, SettingsError, WEIGHT_INCREMENTS_KG};
pub use top_sets::{NewTopSetLog, SetsDone, TopSetLog};

const PAGE: &str = include_str!("../../../frontend/index.html");

pub fn app(database: Database) -> Router {
    Router::new()
        .route("/", get(|| async { Html(PAGE) }))
        .route("/api/program", post(create_program))
        .route("/api/program/coverage", post(cover_program))
        .route("/api/program/review", post(review_program))
        .route("/api/programs/{id}/review", get(review_saved_program))
        .route("/api/programs/{id}/coverage", get(cover_saved_program))
        .route("/api/programs/{id}/adherence", get(compare_with_plan))
        .route(
            "/api/exercises",
            get(search_exercises).post(add_exercise).patch(set_muscles),
        )
        .route("/api/programs", get(list_programs).post(save_program))
        .route(
            "/api/programs/{id}",
            get(open_program)
                .patch(rename_program)
                .delete(delete_program),
        )
        .route("/api/programs/{id}/weeks", post(add_week))
        .route("/api/programs/{id}/weeks/{week}", delete(remove_week))
        .route("/api/programs/{id}/progress", get(show_progress))
        .route(
            "/api/programs/{id}/top-sets",
            get(list_program_top_sets).put(log_top_set),
        )
        .route("/api/top-sets", get(list_exercise_top_sets))
        .route("/api/top-sets/exercises", get(list_logged_exercises))
        .route(
            "/api/top-sets/{id}",
            patch(log_sets_done).delete(delete_top_set_log),
        )
        .route(
            "/api/programs/{id}/regular-sets",
            get(list_program_regular_sets).put(log_regular_sets),
        )
        .route("/api/regular-sets", get(list_exercise_regular_sets))
        .route("/api/regular-sets/{id}", delete(delete_regular_set_log))
        .route(
            "/api/programs/{id}/mobility",
            get(list_program_mobility).put(log_mobility),
        )
        .route("/api/mobility", get(list_position_mobility))
        .route(
            "/api/mobility/drills",
            get(|| async { Json(position_drills()) }),
        )
        .route("/api/mobility/{id}", delete(delete_mobility_log))
        .route(
            "/api/one-rep-maxes",
            get(list_one_rep_maxes)
                .put(set_one_rep_max)
                .delete(delete_one_rep_max),
        )
        .route("/api/one-rep-maxes/estimates", get(estimate_one_rep_maxes))
        .route("/api/cardio", get(list_cardio).post(log_cardio))
        .route("/api/cardio/{id}", delete(delete_cardio_log))
        .route("/api/settings", get(get_settings).patch(change_settings))
        .with_state(database)
}

async fn create_program(
    State(database): State<Database>,
    request: Result<Json<ProgramRequest>, JsonRejection>,
) -> Result<Json<Program>, ApiError> {
    let Json(request) = request?;
    let program = run_blocking(move || generate(&database, &request)).await?;
    Ok(Json(program))
}

/// Shows what a program would train, without saving it.
async fn cover_program(
    State(database): State<Database>,
    request: Result<Json<ProgramRequest>, JsonRejection>,
) -> Result<Json<WeeksCoverage>, ApiError> {
    let Json(request) = request?;
    let coverage = run_blocking(move || {
        let program = generate(&database, &request)?;
        Ok(database.planned_coverage(&program)?)
    })
    .await?;
    Ok(Json(coverage))
}

async fn cover_saved_program(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<ProgramCoverage>, ApiError> {
    let Path(id) = id?;
    let coverage = run_blocking(move || Ok(database.program_coverage(id)?)).await?;
    coverage.map(Json).ok_or_else(ApiError::no_program)
}

#[derive(Deserialize)]
struct ReviewQuery {
    /// Left out, the review uses the goal that the program seems to have.
    goal: Option<ProgramGoal>,
}

/// Reviews a program's design, without saving it.
async fn review_program(
    State(database): State<Database>,
    query: Result<Query<ReviewQuery>, QueryRejection>,
    request: Result<Json<ProgramRequest>, JsonRejection>,
) -> Result<Json<ProgramReview>, ApiError> {
    let Query(query) = query?;
    let Json(request) = request?;
    let review = run_blocking(move || {
        let program = generate(&database, &request)?;
        Ok(database.review_plan(&program, query.goal)?)
    })
    .await?;
    Ok(Json(review))
}

async fn review_saved_program(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
    query: Result<Query<ReviewQuery>, QueryRejection>,
) -> Result<Json<ProgramReview>, ApiError> {
    let Path(id) = id?;
    let Query(query) = query?;
    let review = run_blocking(move || Ok(database.review_program(id, query.goal)?)).await?;
    review.map(Json).ok_or_else(ApiError::no_program)
}

async fn compare_with_plan(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<Adherence>, ApiError> {
    let Path(id) = id?;
    let adherence = run_blocking(move || Ok(database.adherence(id)?)).await?;
    adherence.map(Json).ok_or_else(ApiError::no_program)
}

fn generate(database: &Database, request: &ProgramRequest) -> Result<Program, ApiError> {
    let names = request.exercises.iter().map(|plan| plan.name.as_str());
    let known_exercises = database.known_exercises(names)?;
    Ok(generate_program(request, &known_exercises)?)
}

async fn list_programs(
    State(database): State<Database>,
) -> Result<Json<Vec<ProgramSummary>>, ApiError> {
    let programs = run_blocking(move || Ok(database.programs()?)).await?;
    Ok(Json(programs))
}

/// Generates the program again instead of taking it from the request, so that
/// only programs this server made are saved.
async fn save_program(
    State(database): State<Database>,
    new: Result<Json<NewProgram>, JsonRejection>,
) -> Result<(StatusCode, Json<SavedProgram>), ApiError> {
    let Json(new) = new?;
    let saved = run_blocking(move || {
        let program = generate(&database, &new.settings)?;
        Ok(database.save_program(&new, &program)?)
    })
    .await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn open_program(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<SavedProgram>, ApiError> {
    let Path(id) = id?;
    let saved = run_blocking(move || Ok(database.program(id)?)).await?;
    saved.map(Json).ok_or_else(ApiError::no_program)
}

async fn rename_program(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
    rename: Result<Json<Rename>, JsonRejection>,
) -> Result<Json<ProgramSummary>, ApiError> {
    let Path(id) = id?;
    let Json(rename) = rename?;
    let renamed = run_blocking(move || Ok(database.rename_program(id, &rename)?)).await?;
    renamed.map(Json).ok_or_else(ApiError::no_program)
}

async fn delete_program(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    if run_blocking(move || Ok(database.delete_program(id)?)).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::no_program())
    }
}

async fn add_week(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
    new: Result<Json<NewWeek>, JsonRejection>,
) -> Result<(StatusCode, Json<SavedProgram>), ApiError> {
    let Path(id) = id?;
    let Json(new) = new?;
    let saved = run_blocking(move || Ok(database.add_week(id, &new)?)).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn remove_week(
    State(database): State<Database>,
    path: Result<Path<(i64, usize)>, PathRejection>,
) -> Result<Json<SavedProgram>, ApiError> {
    let Path((id, week)) = path?;
    let saved = run_blocking(move || Ok(database.remove_week(id, week)?)).await?;
    Ok(Json(saved))
}

async fn show_progress(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<Progress>, ApiError> {
    let Path(id) = id?;
    let progress = run_blocking(move || Ok(database.progress(id)?)).await?;
    Ok(Json(progress))
}

async fn list_program_top_sets(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<Vec<TopSetLog>>, ApiError> {
    let Path(id) = id?;
    let logs = run_blocking(move || Ok(database.program_top_sets(id)?)).await?;
    Ok(Json(logs))
}

async fn log_top_set(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
    new: Result<Json<NewTopSetLog>, JsonRejection>,
) -> Result<Json<TopSetLog>, ApiError> {
    let Path(id) = id?;
    let Json(new) = new?;
    let log = run_blocking(move || Ok(database.log_top_set(id, &new)?)).await?;
    Ok(Json(log))
}

#[derive(Deserialize)]
struct ExerciseQuery {
    exercise: String,
}

async fn list_exercise_top_sets(
    State(database): State<Database>,
    query: Result<Query<ExerciseQuery>, QueryRejection>,
) -> Result<Json<Vec<TopSetLog>>, ApiError> {
    let Query(query) = query?;
    let logs = run_blocking(move || Ok(database.exercise_top_sets(&query.exercise)?)).await?;
    Ok(Json(logs))
}

async fn list_logged_exercises(
    State(database): State<Database>,
) -> Result<Json<Vec<String>>, ApiError> {
    let names = run_blocking(move || Ok(database.logged_exercises()?)).await?;
    Ok(Json(names))
}

async fn log_sets_done(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
    done: Result<Json<SetsDone>, JsonRejection>,
) -> Result<Json<TopSetLog>, ApiError> {
    let Path(id) = id?;
    let Json(done) = done?;
    let log = run_blocking(move || Ok(database.log_sets_done(id, &done)?)).await?;
    Ok(Json(log))
}

async fn delete_top_set_log(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    if run_blocking(move || Ok(database.delete_top_set_log(id)?)).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(LogError::NoLog.into())
    }
}

async fn list_program_regular_sets(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<Vec<RegularSetLog>>, ApiError> {
    let Path(id) = id?;
    let logs = run_blocking(move || Ok(database.program_regular_sets(id)?)).await?;
    Ok(Json(logs))
}

async fn log_regular_sets(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
    new: Result<Json<NewRegularSetLog>, JsonRejection>,
) -> Result<Json<RegularSetLog>, ApiError> {
    let Path(id) = id?;
    let Json(new) = new?;
    let log = run_blocking(move || Ok(database.log_regular_sets(id, &new)?)).await?;
    Ok(Json(log))
}

async fn list_exercise_regular_sets(
    State(database): State<Database>,
    query: Result<Query<ExerciseQuery>, QueryRejection>,
) -> Result<Json<Vec<RegularSetLog>>, ApiError> {
    let Query(query) = query?;
    let logs = run_blocking(move || Ok(database.exercise_regular_sets(&query.exercise)?)).await?;
    Ok(Json(logs))
}

async fn delete_regular_set_log(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    if run_blocking(move || Ok(database.delete_regular_set_log(id)?)).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(LogError::NoLog.into())
    }
}

async fn list_program_mobility(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<Json<Vec<MobilityLog>>, ApiError> {
    let Path(id) = id?;
    let logs = run_blocking(move || Ok(database.program_mobility(id)?)).await?;
    Ok(Json(logs))
}

async fn log_mobility(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
    new: Result<Json<NewMobilityLog>, JsonRejection>,
) -> Result<Json<MobilityLog>, ApiError> {
    let Path(id) = id?;
    let Json(new) = new?;
    let log = run_blocking(move || Ok(database.log_mobility(id, &new)?)).await?;
    Ok(Json(log))
}

#[derive(Deserialize)]
struct PositionQuery {
    position: Position,
}

async fn list_position_mobility(
    State(database): State<Database>,
    query: Result<Query<PositionQuery>, QueryRejection>,
) -> Result<Json<Vec<MobilityLog>>, ApiError> {
    let Query(query) = query?;
    let logs = run_blocking(move || Ok(database.position_mobility(query.position)?)).await?;
    Ok(Json(logs))
}

async fn delete_mobility_log(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    if run_blocking(move || Ok(database.delete_mobility_log(id)?)).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(LogError::NoLog.into())
    }
}

async fn list_one_rep_maxes(
    State(database): State<Database>,
) -> Result<Json<Vec<OneRepMax>>, ApiError> {
    let maxes = run_blocking(move || Ok(database.one_rep_maxes()?)).await?;
    Ok(Json(maxes))
}

async fn estimate_one_rep_maxes(
    State(database): State<Database>,
) -> Result<Json<Vec<EstimatedOneRepMax>>, ApiError> {
    let estimates = run_blocking(move || Ok(database.estimated_one_rep_maxes()?)).await?;
    Ok(Json(estimates))
}

async fn set_one_rep_max(
    State(database): State<Database>,
    new: Result<Json<NewOneRepMax>, JsonRejection>,
) -> Result<Json<OneRepMax>, ApiError> {
    let Json(new) = new?;
    let max = run_blocking(move || Ok(database.set_one_rep_max(&new)?)).await?;
    Ok(Json(max))
}

/// Succeeds even without a 1RM to delete, because the result is the same.
async fn delete_one_rep_max(
    State(database): State<Database>,
    query: Result<Query<ExerciseQuery>, QueryRejection>,
) -> Result<StatusCode, ApiError> {
    let Query(query) = query?;
    run_blocking(move || Ok(database.delete_one_rep_max(&query.exercise)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_cardio(State(database): State<Database>) -> Result<Json<Vec<CardioLog>>, ApiError> {
    let logs = run_blocking(move || Ok(database.cardio_logs()?)).await?;
    Ok(Json(logs))
}

async fn log_cardio(
    State(database): State<Database>,
    new: Result<Json<NewCardioLog>, JsonRejection>,
) -> Result<(StatusCode, Json<CardioLog>), ApiError> {
    let Json(new) = new?;
    let log = run_blocking(move || Ok(database.log_cardio(&new)?)).await?;
    Ok((StatusCode::CREATED, Json(log)))
}

async fn delete_cardio_log(
    State(database): State<Database>,
    id: Result<Path<i64>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Path(id) = id?;
    if run_blocking(move || Ok(database.delete_cardio_log(id)?)).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(LogError::NoLog.into())
    }
}

async fn get_settings(State(database): State<Database>) -> Result<Json<Settings>, ApiError> {
    let settings = run_blocking(move || Ok(database.settings()?)).await?;
    Ok(Json(settings))
}

async fn change_settings(
    State(database): State<Database>,
    change: Result<Json<SettingsChange>, JsonRejection>,
) -> Result<Json<Settings>, ApiError> {
    let Json(change) = change?;
    let settings = run_blocking(move || Ok(database.change_settings(&change)?)).await?;
    Ok(Json(settings))
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    search: String,
}

async fn search_exercises(
    State(database): State<Database>,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Result<Json<Vec<Exercise>>, ApiError> {
    let Query(query) = query?;
    let found = run_blocking(move || Ok(database.search_exercises(&query.search)?)).await?;
    Ok(Json(found))
}

async fn add_exercise(
    State(database): State<Database>,
    new: Result<Json<NewExercise>, JsonRejection>,
) -> Result<(StatusCode, Json<Exercise>), ApiError> {
    let Json(new) = new?;
    let added = run_blocking(move || Ok(database.add_exercise(&new)?)).await?;
    Ok((StatusCode::CREATED, Json(added)))
}

async fn set_muscles(
    State(database): State<Database>,
    new: Result<Json<NewMuscles>, JsonRejection>,
) -> Result<Json<Exercise>, ApiError> {
    let Json(new) = new?;
    let exercise = run_blocking(move || Ok(database.set_muscles(&new)?)).await?;
    Ok(Json(exercise))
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
    fn no_program() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: "That program doesn't exist. It may have been deleted.".to_owned(),
        }
    }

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
            AddError::NotInList => StatusCode::NOT_FOUND,
            AddError::BlankName
            | AddError::LongName
            | AddError::InvalidRepRange(_)
            | AddError::TooManyStrengthReps
            | AddError::RepeatedMuscle => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl From<SaveError> for ApiError {
    fn from(error: SaveError) -> Self {
        let status = match error {
            SaveError::Database(error) => return error.into(),
            SaveError::AlreadyExists { .. } => StatusCode::CONFLICT,
            SaveError::BlankName | SaveError::LongName => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl From<LogError> for ApiError {
    fn from(error: LogError) -> Self {
        let status = match error {
            LogError::Database(error) => return error.into(),
            LogError::NoProgram => return Self::no_program(),
            LogError::NoTopSet | LogError::NoRegularSets | LogError::NoDrill | LogError::NoLog => {
                StatusCode::NOT_FOUND
            }
            LogError::InvalidDate
            | LogError::FutureDate
            | LogError::InvalidWeight
            | LogError::InvalidRegularWeight
            | LogError::InvalidSets
            | LogError::InvalidReps
            | LogError::InvalidRpe
            | LogError::NoDropsets
            | LogError::InvalidDropsets
            | LogError::NoBackoffSets
            | LogError::NotOneCount
            | LogError::NoDrillWeight
            | LogError::UnusedDrillWeight
            | LogError::InvalidBackoffSets => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl From<WeekError> for ApiError {
    fn from(error: WeekError) -> Self {
        let status = match error {
            WeekError::Database(error) => return error.into(),
            WeekError::Request(error) => return error.into(),
            WeekError::NoProgram => return Self::no_program(),
            WeekError::WeeksChanged | WeekError::HasLogs => StatusCode::CONFLICT,
            WeekError::NotEmerging
            | WeekError::TooManyWeeks
            | WeekError::RepeatAfterEasier
            | WeekError::NotLastWeek
            | WeekError::FirstWeek => StatusCode::UNPROCESSABLE_ENTITY,
        };
        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl From<CardioError> for ApiError {
    fn from(error: CardioError) -> Self {
        match error {
            CardioError::Log(error) => error.into(),
            CardioError::BlankActivity
            | CardioError::LongActivity
            | CardioError::InvalidMinutes
            | CardioError::InvalidDistance
            | CardioError::InvalidHeartRate => Self {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                message: error.to_string(),
            },
        }
    }
}

impl From<OneRepMaxError> for ApiError {
    fn from(error: OneRepMaxError) -> Self {
        match error {
            OneRepMaxError::Database(error) => error.into(),
            OneRepMaxError::BlankName
            | OneRepMaxError::LongName
            | OneRepMaxError::InvalidWeight => Self {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                message: error.to_string(),
            },
        }
    }
}

impl From<SettingsError> for ApiError {
    fn from(error: SettingsError) -> Self {
        match error {
            SettingsError::Database(error) => error.into(),
            SettingsError::InvalidIncrement => Self {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                message: error.to_string(),
            },
        }
    }
}

impl From<PathRejection> for ApiError {
    fn from(rejection: PathRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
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
