use std::collections::{BTreeSet, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::prilepin::{Intensity, Prescription, Volume, prescribe};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Day {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeekRequest {
    pub intensity: Intensity,
    pub volume: Volume,
    pub exercises: Vec<ExercisePlan>,
}

/// An exercise and the days to do it on.
#[derive(Debug, Clone, Deserialize)]
pub struct ExercisePlan {
    pub name: String,
    pub days: BTreeSet<Day>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Week {
    /// One workout for each training day, Monday first. Rest days are left out.
    pub workouts: Vec<Workout>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Workout {
    pub day: Day,
    pub exercises: Vec<PlannedExercise>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedExercise {
    pub name: String,
    #[serde(flatten)]
    pub prescription: Prescription,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    NoExercises,
    BlankName,
    NoDays { exercise: String },
    DuplicateExercise { exercise: String },
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoExercises => write!(f, "Add at least one exercise."),
            Self::BlankName => write!(f, "Every exercise needs a name."),
            Self::NoDays { exercise } => write!(f, "Pick at least one day for {exercise}."),
            Self::DuplicateExercise { exercise } => {
                write!(f, "{exercise} is listed more than once.")
            }
        }
    }
}

impl std::error::Error for RequestError {}

/// Builds the week's workouts. Exercises keep the order they were given in.
pub fn generate_week(request: &WeekRequest) -> Result<Week, RequestError> {
    validate(request)?;

    let prescription = prescribe(request.intensity, request.volume);
    let training_days: BTreeSet<Day> = request
        .exercises
        .iter()
        .flat_map(|exercise| exercise.days.iter().copied())
        .collect();
    let workouts = training_days
        .into_iter()
        .map(|day| Workout {
            day,
            exercises: request
                .exercises
                .iter()
                .filter(|exercise| exercise.days.contains(&day))
                .map(|exercise| PlannedExercise {
                    name: exercise.name.trim().to_owned(),
                    prescription,
                })
                .collect(),
        })
        .collect();
    Ok(Week { workouts })
}

fn validate(request: &WeekRequest) -> Result<(), RequestError> {
    if request.exercises.is_empty() {
        return Err(RequestError::NoExercises);
    }
    let mut seen = HashSet::new();
    for exercise in &request.exercises {
        let name = exercise.name.trim();
        if name.is_empty() {
            return Err(RequestError::BlankName);
        }
        if exercise.days.is_empty() {
            return Err(RequestError::NoDays {
                exercise: name.to_owned(),
            });
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(RequestError::DuplicateExercise {
                exercise: name.to_owned(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(exercises: &[(&str, &[Day])]) -> WeekRequest {
        WeekRequest {
            intensity: Intensity::Moderate,
            volume: Volume::Medium,
            exercises: exercises
                .iter()
                .map(|(name, days)| ExercisePlan {
                    name: (*name).to_owned(),
                    days: days.iter().copied().collect(),
                })
                .collect(),
        }
    }

    #[test]
    fn groups_exercises_by_day_in_week_order() {
        let week = generate_week(&request(&[
            ("Squat", &[Day::Friday, Day::Monday]),
            (" Snatch ", &[Day::Monday]),
        ]))
        .unwrap();

        let summary: Vec<(Day, Vec<&str>)> = week
            .workouts
            .iter()
            .map(|workout| {
                let names = workout.exercises.iter().map(|e| e.name.as_str()).collect();
                (workout.day, names)
            })
            .collect();
        assert_eq!(
            summary,
            [
                (Day::Monday, vec!["Squat", "Snatch"]),
                (Day::Friday, vec!["Squat"]),
            ]
        );
    }

    #[test]
    fn applies_the_weeks_intensity_and_volume() {
        let mut request = request(&[("Squat", &[Day::Monday])]);
        request.intensity = Intensity::Heavy;
        request.volume = Volume::Low;

        let week = generate_week(&request).unwrap();

        assert_eq!(
            week.workouts[0].exercises[0].prescription,
            prescribe(Intensity::Heavy, Volume::Low)
        );
    }

    #[test]
    fn rejects_incomplete_requests() {
        assert_eq!(generate_week(&request(&[])), Err(RequestError::NoExercises));
        assert_eq!(
            generate_week(&request(&[("  ", &[Day::Monday])])),
            Err(RequestError::BlankName)
        );
        assert_eq!(
            generate_week(&request(&[("Squat", &[])])),
            Err(RequestError::NoDays {
                exercise: "Squat".to_owned()
            })
        );
        assert_eq!(
            generate_week(&request(&[
                ("Squat", &[Day::Monday]),
                ("squat", &[Day::Friday]),
            ])),
            Err(RequestError::DuplicateExercise {
                exercise: "squat".to_owned()
            })
        );
    }
}
