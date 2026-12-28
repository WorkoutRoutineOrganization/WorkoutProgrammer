use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::goal::KnownExercise;
use crate::intensity::{Intensity, MAX_CHOSEN_REPS, Prescription, Volume, prescribe};
use crate::rep_range::RepRange;
use crate::top_set::{MAX_HEAVY_REPS, MAX_TOP_SET_REPS, add_top_set};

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
///
/// Weeks used to choose the top set reps too. Unknown fields are refused so that
/// such a choice isn't silently ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeekSettings {
    pub intensity: Intensity,
    pub volume: Volume,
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
    /// Light and Max weeks go without.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub top_set: bool,
    /// The reps in the top set, up to [`MAX_TOP_SET_REPS`]. More than five makes it
    /// a volume top set, followed by dropsets of fewer reps. Left out, each week's
    /// intensity and volume choose them. Only used with `top_set`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_set_reps: Option<u8>,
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
    TopSetOutsideRange { exercise: String, range: RepRange },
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
            Self::TopSetOutsideRange { exercise, range } => write!(
                f,
                "The top set for {exercise} must be within its suggested {} to {} reps, and at most {MAX_TOP_SET_REPS}.",
                range.min(),
                range.max()
            ),
            Self::NoTopSet { exercise, range } if range.min() <= MAX_TOP_SET_REPS => write!(
                f,
                "{exercise} is suggested for {} to {} reps, so auto can't pick a top set for it. Choose a volume topset of {} to {} reps.",
                range.min(),
                range.max(),
                range.min(),
                range.max().min(MAX_TOP_SET_REPS)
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
/// `known_exercises` holds what is known about the exercises in the list, by their
/// names as written in the request, without surrounding spaces.
pub fn generate_program(
    request: &ProgramRequest,
    known_exercises: &HashMap<String, KnownExercise>,
) -> Result<Program, RequestError> {
    validate(request, known_exercises)?;

    let weeks = request
        .weeks
        .iter()
        .map(|&settings| generate_week(settings, &request.exercises, known_exercises))
        .collect();
    Ok(Program { weeks })
}

fn generate_week(
    settings: WeekSettings,
    exercises: &[ExercisePlan],
    known_exercises: &HashMap<String, KnownExercise>,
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
                    let known = known_exercises.get(name).copied();
                    let rep_range = known.map(|known| known.rep_range);
                    let WeekSettings { intensity, volume } = settings;
                    let mut prescription = prescribe(intensity, volume, known, exercise.reps);
                    if exercise.top_set {
                        prescription = add_top_set(
                            prescription,
                            intensity,
                            volume,
                            rep_range,
                            exercise.top_set_reps,
                        );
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
    known_exercises: &HashMap<String, KnownExercise>,
) -> Result<(), RequestError> {
    if request.weeks.is_empty() {
        return Err(RequestError::NoWeeks);
    }
    if request.weeks.len() > MAX_WEEKS {
        return Err(RequestError::TooManyWeeks);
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
        let rep_range = known_exercises.get(name).map(|known| known.rep_range);
        if exercise.top_set {
            validate_top_set(name, exercise.top_set_reps, rep_range)?;
        }
        if let Some(reps) = exercise.reps {
            let range = rep_range.unwrap_or(ANY_CHOSEN_REPS);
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

/// Checks that an exercise's suggested reps allow its top set.
fn validate_top_set(
    exercise: &str,
    chosen_reps: Option<u8>,
    rep_range: Option<RepRange>,
) -> Result<(), RequestError> {
    if chosen_reps.is_some_and(|reps| !(1..=MAX_TOP_SET_REPS).contains(&reps)) {
        return Err(RequestError::InvalidTopSetReps);
    }
    let Some(range) = rep_range else {
        return Ok(());
    };
    let exercise = exercise.to_owned();
    match chosen_reps {
        _ if range.min() > MAX_TOP_SET_REPS => Err(RequestError::NoTopSet { exercise, range }),
        None if range.min() > MAX_HEAVY_REPS => Err(RequestError::NoTopSet { exercise, range }),
        Some(reps) if !range.contains(reps) => {
            Err(RequestError::TopSetOutsideRange { exercise, range })
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::Goal;

    const MODERATE: WeekSettings = WeekSettings {
        intensity: Intensity::Moderate,
        volume: Volume::Medium,
    };
    const HEAVY: WeekSettings = WeekSettings {
        intensity: Intensity::Heavy,
        volume: Volume::Low,
    };

    fn known(goal: Goal, min: u8, max: u8) -> KnownExercise {
        KnownExercise {
            goal,
            rep_range: RepRange::new(min, max).unwrap(),
        }
    }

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
                    top_set_reps: None,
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
        let curl = known(Goal::Bodybuilding, 8, 20);
        let known_exercises = HashMap::from([("Curl".to_owned(), curl)]);

        let program = generate_program(&request, &known_exercises).unwrap();

        let exercises = &program.weeks[0].workouts[0].exercises;
        assert_eq!(exercises[0].rep_range, Some(curl.rep_range));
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
        let known_exercises =
            HashMap::from([("Snatch".to_owned(), known(Goal::Competition, 1, 3))]);
        let is_allowed = |name: &str, reps: u8| {
            let mut request = request(&[(name, &[Day::Monday])]);
            request.exercises[0].reps = Some(reps);
            generate_program(&request, &known_exercises).is_ok()
        };
        assert!(is_allowed("Snatch", 3));
        assert!(!is_allowed("Snatch", 4));
        assert!(is_allowed("Mystery", 12));
        assert!(!is_allowed("Mystery", 13));
        assert!(!is_allowed("Mystery", 0));
    }

    #[test]
    fn each_exercise_has_its_own_top_set() {
        let day: &[Day] = &[Day::Monday];
        let mut request = request(&[("Squat", day), ("Press", day), ("Row", day), ("Bench", day)]);
        let choices = [
            (true, Some(8)),
            (true, Some(2)),
            (true, None),
            (false, None),
        ];
        for (exercise, (top_set, reps)) in request.exercises.iter_mut().zip(choices) {
            exercise.top_set = top_set;
            exercise.top_set_reps = reps;
        }
        request.weeks = vec![MODERATE, HEAVY];

        let program = generate_program(&request, &HashMap::new()).unwrap();

        let reps = |week: &Week| -> Vec<Option<u8>> {
            let exercises = week.workouts[0].exercises.iter();
            exercises
                .map(|exercise| exercise.prescription.top_set.map(|top_set| top_set.reps))
                .collect()
        };
        assert_eq!(reps(&program.weeks[0]), [Some(8), Some(2), Some(3), None]);
        assert_eq!(reps(&program.weeks[1]), [Some(8), Some(2), Some(1), None]);
    }

    #[test]
    fn top_sets_must_suit_the_exercise() {
        let known_exercises = HashMap::from([
            ("Snatch".to_owned(), known(Goal::Competition, 1, 3)),
            ("Curl".to_owned(), known(Goal::Bodybuilding, 8, 20)),
            ("Calf raise".to_owned(), known(Goal::Bodybuilding, 15, 30)),
        ]);
        let result = |name: &str, reps| {
            let mut request = request(&[(name, &[Day::Monday])]);
            request.exercises[0].top_set = true;
            request.exercises[0].top_set_reps = reps;
            generate_program(&request, &known_exercises).map(|_| ())
        };
        let outside = |name: &str| {
            Err(RequestError::TopSetOutsideRange {
                exercise: name.to_owned(),
                range: known_exercises[name].rep_range,
            })
        };
        let none = |name: &str| {
            Err(RequestError::NoTopSet {
                exercise: name.to_owned(),
                range: known_exercises[name].rep_range,
            })
        };
        assert_eq!(result("Snatch", None), Ok(()));
        assert_eq!(result("Snatch", Some(3)), Ok(()));
        assert_eq!(result("Snatch", Some(8)), outside("Snatch"));
        assert_eq!(result("Curl", None), none("Curl"));
        assert_eq!(result("Curl", Some(6)), outside("Curl"));
        assert_eq!(result("Curl", Some(8)), Ok(()));
        assert_eq!(result("Calf raise", Some(12)), none("Calf raise"));
        assert_eq!(result("Mystery", Some(12)), Ok(()));
        for reps in [0, 13] {
            let invalid = Err(RequestError::InvalidTopSetReps);
            assert_eq!(result("Mystery", Some(reps)), invalid);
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
