use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::intensity::{Intensity, MAX_CHOSEN_REPS, Prescription, Volume, prescribe};
use crate::rep_range::RepRange;
use crate::top_set::{MAX_HEAVY_REPS, MAX_TOP_SET_REPS, add_top_set, suits};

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

/// The most weeks in one program.
pub const MAX_WEEKS: usize = 52;

/// The reps that can be chosen for an exercise that isn't in the list.
const ANY_CHOSEN_REPS: RepRange = RepRange::up_to(MAX_CHOSEN_REPS);

/// The weeks to plan, in order, and the exercises to do in each of them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgramRequest {
    pub weeks: Vec<WeekSettings>,
    pub exercises: Vec<ExercisePlan>,
}

/// How hard a week is and how much work it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeekSettings {
    pub intensity: Intensity,
    pub volume: Volume,
    /// The reps in this week's top sets, up to [`MAX_TOP_SET_REPS`]. More than five
    /// makes them volume top sets, followed by dropsets of the same reps. Left out,
    /// the intensity and volume choose them, or leave top sets out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_set_reps: Option<u8>,
}

/// An exercise and the days to do it on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExercisePlan {
    pub name: String,
    pub days: BTreeSet<Day>,
    /// The reps per set, up to [`MAX_CHOSEN_REPS`]. Left out, the week's settings
    /// choose them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u8>,
    /// Whether to start with a top set and do the rest as backoff sets or dropsets.
    /// Weeks whose top sets don't suit the exercise go without.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub top_set: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Program {
    /// One week for each of the requested settings, in the same order.
    pub weeks: Vec<Week>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Week {
    #[serde(flatten)]
    pub settings: WeekSettings,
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
    NoWeeks,
    TooManyWeeks,
    NoExercises,
    BlankName,
    NoDays { exercise: String },
    DuplicateExercise { exercise: String },
    RepsOutsideRange { exercise: String, range: RepRange },
    InvalidTopSetReps,
    NoTopSet { exercise: String, range: RepRange },
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWeeks => write!(f, "Add at least one week."),
            Self::TooManyWeeks => write!(f, "A program can have at most {MAX_WEEKS} weeks."),
            Self::NoExercises => write!(f, "Add at least one exercise."),
            Self::BlankName => write!(f, "Every exercise needs a name."),
            Self::NoDays { exercise } => write!(f, "Pick at least one day for {exercise}."),
            Self::DuplicateExercise { exercise } => {
                write!(f, "{exercise} is listed more than once.")
            }
            Self::RepsOutsideRange { exercise, range } => write!(
                f,
                "Reps for {exercise} must be within its suggested {} to {}, and at most {MAX_CHOSEN_REPS}.",
                range.min(),
                range.max()
            ),
            Self::InvalidTopSetReps => {
                write!(f, "Top sets must have 1 to {MAX_TOP_SET_REPS} reps.")
            }
            Self::NoTopSet { exercise, range } if range.min() <= MAX_TOP_SET_REPS => write!(
                f,
                "{exercise} is suggested for {} to {} reps, so it needs a week with a volume top set of {} to {MAX_TOP_SET_REPS}.",
                range.min(),
                range.max(),
                MAX_HEAVY_REPS + 1
            ),
            Self::NoTopSet { exercise, range } => write!(
                f,
                "{exercise} can't have a top set. Top sets have at most {MAX_TOP_SET_REPS} reps, and it is suggested for {} to {}.",
                range.min(),
                range.max()
            ),
        }
    }
}

impl std::error::Error for RequestError {}

/// Builds every week's workouts. Exercises keep the order they were given in.
///
/// `rep_ranges` holds the suggested reps for each known exercise, by its name as
/// written in the request, without surrounding spaces.
pub fn generate_program(
    request: &ProgramRequest,
    rep_ranges: &HashMap<String, RepRange>,
) -> Result<Program, RequestError> {
    validate(request, rep_ranges)?;

    let weeks = request
        .weeks
        .iter()
        .map(|&settings| generate_week(settings, &request.exercises, rep_ranges))
        .collect();
    Ok(Program { weeks })
}

fn generate_week(
    settings: WeekSettings,
    exercises: &[ExercisePlan],
    rep_ranges: &HashMap<String, RepRange>,
) -> Week {
    let training_days: BTreeSet<Day> = exercises
        .iter()
        .flat_map(|exercise| exercise.days.iter().copied())
        .collect();
    let workouts = training_days
        .into_iter()
        .map(|day| Workout {
            day,
            exercises: exercises
                .iter()
                .filter(|exercise| exercise.days.contains(&day))
                .map(|exercise| {
                    let name = exercise.name.trim();
                    let rep_range = rep_ranges.get(name).copied();
                    let WeekSettings {
                        intensity,
                        volume,
                        top_set_reps,
                    } = settings;
                    let mut prescription = prescribe(intensity, volume, rep_range, exercise.reps);
                    if exercise.top_set {
                        prescription =
                            add_top_set(prescription, intensity, volume, rep_range, top_set_reps);
                    }
                    PlannedExercise {
                        name: name.to_owned(),
                        rep_range,
                        prescription,
                    }
                })
                .collect(),
        })
        .collect();
    Week { settings, workouts }
}

fn validate(
    request: &ProgramRequest,
    rep_ranges: &HashMap<String, RepRange>,
) -> Result<(), RequestError> {
    if request.weeks.is_empty() {
        return Err(RequestError::NoWeeks);
    }
    if request.weeks.len() > MAX_WEEKS {
        return Err(RequestError::TooManyWeeks);
    }
    let is_top_set = |reps| (1..=MAX_TOP_SET_REPS).contains(&reps);
    if !request
        .weeks
        .iter()
        .all(|week| week.top_set_reps.is_none_or(is_top_set))
    {
        return Err(RequestError::InvalidTopSetReps);
    }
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
        if exercise.top_set
            && let Some(&range) = rep_ranges.get(name)
            && !request
                .weeks
                .iter()
                .any(|week| suits(range, week.top_set_reps))
        {
            return Err(RequestError::NoTopSet {
                exercise: name.to_owned(),
                range,
            });
        }
        if let Some(reps) = exercise.reps {
            let range = rep_ranges.get(name).copied().unwrap_or(ANY_CHOSEN_REPS);
            if reps > MAX_CHOSEN_REPS || !range.contains(reps) {
                return Err(RequestError::RepsOutsideRange {
                    exercise: name.to_owned(),
                    range,
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODERATE: WeekSettings = WeekSettings {
        intensity: Intensity::Moderate,
        volume: Volume::Medium,
        top_set_reps: None,
    };
    const HEAVY: WeekSettings = WeekSettings {
        intensity: Intensity::Heavy,
        volume: Volume::Low,
        top_set_reps: None,
    };

    fn request(exercises: &[(&str, &[Day])]) -> ProgramRequest {
        ProgramRequest {
            weeks: vec![MODERATE],
            exercises: exercises
                .iter()
                .map(|(name, days)| ExercisePlan {
                    name: (*name).to_owned(),
                    days: days.iter().copied().collect(),
                    reps: None,
                    top_set: false,
                })
                .collect(),
        }
    }

    #[test]
    fn groups_exercises_by_day_in_week_order() {
        let program = generate_program(
            &request(&[
                ("Squat", &[Day::Friday, Day::Monday]),
                (" Snatch ", &[Day::Monday]),
            ]),
            &HashMap::new(),
        )
        .unwrap();

        let summary: Vec<(Day, Vec<&str>)> = program.weeks[0]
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
    fn applies_each_weeks_settings_in_order() {
        let mut request = request(&[("Squat", &[Day::Monday])]);
        request.weeks = vec![HEAVY, MODERATE, HEAVY];

        let program = generate_program(&request, &HashMap::new()).unwrap();

        let settings: Vec<WeekSettings> = program.weeks.iter().map(|week| week.settings).collect();
        assert_eq!(settings, request.weeks);
        for week in &program.weeks {
            assert_eq!(
                week.workouts[0].exercises[0].prescription,
                prescribe(week.settings.intensity, week.settings.volume, None, None)
            );
        }
    }

    #[test]
    fn limits_the_number_of_weeks() {
        let mut request = request(&[("Squat", &[Day::Monday])]);
        request.weeks = vec![];
        assert_eq!(
            generate_program(&request, &HashMap::new()),
            Err(RequestError::NoWeeks)
        );
        request.weeks = vec![MODERATE; MAX_WEEKS];
        assert!(generate_program(&request, &HashMap::new()).is_ok());
        request.weeks.push(MODERATE);
        assert_eq!(
            generate_program(&request, &HashMap::new()),
            Err(RequestError::TooManyWeeks)
        );
    }

    #[test]
    fn applies_each_exercises_rep_range() {
        let mut request = request(&[(" Curl ", &[Day::Monday]), ("Mystery", &[Day::Monday])]);
        request.weeks = vec![HEAVY];
        let curl = RepRange::new(8, 20).unwrap();
        let rep_ranges = HashMap::from([("Curl".to_owned(), curl)]);

        let program = generate_program(&request, &rep_ranges).unwrap();

        let exercises = &program.weeks[0].workouts[0].exercises;
        assert_eq!(exercises[0].rep_range, Some(curl));
        assert_eq!(
            exercises[0].prescription,
            prescribe(Intensity::Heavy, Volume::Low, Some(curl), None)
        );
        assert_eq!(exercises[1].rep_range, None);
        assert_eq!(
            exercises[1].prescription,
            prescribe(Intensity::Heavy, Volume::Low, None, None)
        );
    }

    #[test]
    fn chosen_reps_must_suit_the_exercise() {
        let rep_ranges = HashMap::from([("Snatch".to_owned(), RepRange::new(1, 3).unwrap())]);
        let is_allowed = |name: &str, reps: u8| {
            let mut request = request(&[(name, &[Day::Monday])]);
            request.exercises[0].reps = Some(reps);
            generate_program(&request, &rep_ranges).is_ok()
        };
        assert!(is_allowed("Snatch", 3));
        assert!(!is_allowed("Snatch", 4));
        assert!(is_allowed("Mystery", 12));
        assert!(!is_allowed("Mystery", 13));
        assert!(!is_allowed("Mystery", 0));
    }

    #[test]
    fn only_marked_exercises_get_the_weeks_top_set() {
        let mut request = request(&[("Squat", &[Day::Monday]), ("Bench", &[Day::Monday])]);
        request.exercises[0].top_set = true;
        request.weeks = vec![MODERATE, MODERATE];
        request.weeks[1].top_set_reps = Some(2);

        let program = generate_program(&request, &HashMap::new()).unwrap();

        let reps = program.weeks.iter().map(|week| {
            let exercises = &week.workouts[0].exercises;
            assert_eq!(exercises[1].prescription.top_set, None);
            exercises[0].prescription.top_set.unwrap().reps
        });
        assert_eq!(reps.collect::<Vec<_>>(), [3, 2]);
    }

    #[test]
    fn exercises_only_have_top_sets_in_weeks_that_suit_them() {
        let curl = RepRange::new(8, 20).unwrap();
        let rep_ranges = HashMap::from([("Curl".to_owned(), curl)]);
        let mut request = request(&[("Curl", &[Day::Monday])]);
        request.exercises[0].top_set = true;
        request.weeks = vec![MODERATE, MODERATE];
        request.weeks[1].top_set_reps = Some(10);

        let program = generate_program(&request, &rep_ranges).unwrap();

        let reps = program.weeks.iter().map(|week| {
            let top_set = week.workouts[0].exercises[0].prescription.top_set;
            top_set.map(|top_set| top_set.reps)
        });
        assert_eq!(reps.collect::<Vec<_>>(), [None, Some(10)]);
    }

    #[test]
    fn rejects_unsuitable_top_sets() {
        let curl = RepRange::new(8, 20).unwrap();
        let rep_ranges = HashMap::from([("Curl".to_owned(), curl)]);
        let mut request = request(&[("Curl", &[Day::Monday])]);
        request.exercises[0].top_set = true;
        assert_eq!(
            generate_program(&request, &rep_ranges),
            Err(RequestError::NoTopSet {
                exercise: "Curl".to_owned(),
                range: curl
            })
        );
        for reps in [0, 13] {
            request.weeks[0].top_set_reps = Some(reps);
            assert_eq!(
                generate_program(&request, &HashMap::new()),
                Err(RequestError::InvalidTopSetReps)
            );
        }
    }

    #[test]
    fn rejects_incomplete_requests() {
        assert_eq!(
            generate_program(&request(&[]), &HashMap::new()),
            Err(RequestError::NoExercises)
        );
        assert_eq!(
            generate_program(&request(&[("  ", &[Day::Monday])]), &HashMap::new()),
            Err(RequestError::BlankName)
        );
        assert_eq!(
            generate_program(&request(&[("Squat", &[])]), &HashMap::new()),
            Err(RequestError::NoDays {
                exercise: "Squat".to_owned()
            })
        );
        assert_eq!(
            generate_program(
                &request(&[("Squat", &[Day::Monday]), ("squat", &[Day::Friday]),]),
                &HashMap::new()
            ),
            Err(RequestError::DuplicateExercise {
                exercise: "squat".to_owned()
            })
        );
    }
}
