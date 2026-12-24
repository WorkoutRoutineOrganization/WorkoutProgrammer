use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::prilepin::{Intensity, Prescription, Volume, prescribe};
use crate::rep_range::RepRange;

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
    /// The exercise's suggested reps per set, if it is a known exercise.
    pub rep_range: Option<RepRange>,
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
///
/// `rep_ranges` holds the suggested reps for each known exercise, by its name as
/// written in the request, without surrounding spaces.
pub fn generate_week(
    request: &WeekRequest,
    rep_ranges: &HashMap<String, RepRange>,
) -> Result<Week, RequestError> {
    validate(request)?;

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
                .map(|exercise| {
                    let name = exercise.name.trim();
                    let rep_range = rep_ranges.get(name).copied();
                    PlannedExercise {
                        name: name.to_owned(),
                        rep_range,
                        prescription: prescribe(request.intensity, request.volume, rep_range),
                    }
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
        let week = generate_week(
            &request(&[
                ("Squat", &[Day::Friday, Day::Monday]),
                (" Snatch ", &[Day::Monday]),
            ]),
            &HashMap::new(),
        )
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
    fn applies_the_weeks_settings_and_each_rep_range() {
        let mut request = request(&[(" Curl ", &[Day::Monday]), ("Mystery", &[Day::Monday])]);
        request.intensity = Intensity::Heavy;
        request.volume = Volume::Low;
        let curl = RepRange::new(8, 20).unwrap();
        let rep_ranges = HashMap::from([("Curl".to_owned(), curl)]);

        let week = generate_week(&request, &rep_ranges).unwrap();

        let exercises = &week.workouts[0].exercises;
        assert_eq!(exercises[0].rep_range, Some(curl));
        assert_eq!(
            exercises[0].prescription,
            prescribe(Intensity::Heavy, Volume::Low, Some(curl))
        );
        assert_eq!(exercises[1].rep_range, None);
        assert_eq!(
            exercises[1].prescription,
            prescribe(Intensity::Heavy, Volume::Low, None)
        );
    }

    #[test]
    fn rejects_incomplete_requests() {
        assert_eq!(
            generate_week(&request(&[]), &HashMap::new()),
            Err(RequestError::NoExercises)
        );
        assert_eq!(
            generate_week(&request(&[("  ", &[Day::Monday])]), &HashMap::new()),
            Err(RequestError::BlankName)
        );
        assert_eq!(
            generate_week(&request(&[("Squat", &[])]), &HashMap::new()),
            Err(RequestError::NoDays {
                exercise: "Squat".to_owned()
            })
        );
        assert_eq!(
            generate_week(
                &request(&[("Squat", &[Day::Monday]), ("squat", &[Day::Friday]),]),
                &HashMap::new()
            ),
            Err(RequestError::DuplicateExercise {
                exercise: "squat".to_owned()
            })
        );
    }
}
