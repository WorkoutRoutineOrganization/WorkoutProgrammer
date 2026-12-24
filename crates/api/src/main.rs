use std::env;
use std::error::Error;

use tokio::net::TcpListener;
use workout_api::ExerciseDb;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let port: u16 = match env::var("PORT") {
        Ok(port) => port.parse()?,
        Err(_) => 3000,
    };
    let database = env::var_os("DATABASE_PATH").unwrap_or_else(|| "workouts.db".into());
    let exercises = ExerciseDb::open(&database)
        .map_err(|error| format!("Couldn't open {}: {error}", database.display()))?;
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    println!("Listening on http://{}", listener.local_addr()?);
    axum::serve(listener, workout_api::app(exercises)).await?;
    Ok(())
}
