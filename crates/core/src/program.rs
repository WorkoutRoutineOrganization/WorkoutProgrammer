use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::goal::KnownExercise;
use crate::intensity::{
    Intensity, MAX_CHOSEN_REPS, MIN_ENDURANCE_REPS, Prescription, Volume, endurance_reps,
    prescribe, prescribe_endurance,
};
use crate::mobility::{Drill, MobilityPlan, Position, drill};
use crate::rep_range::RepRange;
use crate::top_set::{
    MAX_BACKOFF_DROP, MAX_BACKOFF_SETS, MAX_HEAVY_REPS, MAX_TOP_SET_REPS, TopSetChoice,
    add_top_set, drop_needed, has_top_sets,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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

impl Day {
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];
}

/// The most weeks in one program.
pub const MAX_WEEKS: usize = 52;

/// The reps that can be chosen for an exercise that isn't in the list.
const ANY_CHOSEN_REPS: RepRange = RepRange::up_to(MAX_CHOSEN_REPS);

/// How the weeks of a program are decided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// All of them in advance.
    #[default]
    PlannedWeeks,
    /// Mike Tuchscherer's emerging strategies: one week is repeated for as long as it
    /// works. Then come easier weeks, and a block that repeats a changed week.
    EmergingStrategies,
}

impl Method {
    fn is_planned(&self) -> bool {
        *self == Self::PlannedWeeks
    }
}

/// The weeks to plan, in order, and the exercises to do in each of them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgramRequest {
    #[serde(default, skip_serializing_if = "Method::is_planned")]
    pub method: Method,
    /// For emerging strategies, only the week to repeat.
    pub weeks: Vec<WeekSettings>,
    pub exercises: Vec<ExercisePlan>,
    /// Each position at most once. They keep the order they were given in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mobility: Vec<MobilityPlan>,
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
///
/// Exercises used to have one top set for all of their days. Unknown fields are
/// refused so that such a choice isn't silently ignored.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExercisePlan {
    pub name: String,
    pub days: BTreeSet<Day>,
    /// The reps per set, up to [`MAX_CHOSEN_REPS`]. Left out, the week's settings
    /// choose them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u8>,
    /// The top set on each day that starts with one, so that days can differ. The
    /// other days, and all days in Light and Max weeks, go without.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub top_sets: BTreeMap<Day, TopSetChoice>,
    /// The days with long sets for strength endurance, in every week. These days can't
    /// have a top set, and ignore `reps`.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub endurance_days: BTreeSet<Day>,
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
    /// Only for emerging strategies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<BlockWeek>,
    /// One workout for each training day, Monday first. Rest days are left out.
    pub workouts: Vec<Workout>,
}

/// Where a week is in a program that follows emerging strategies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockWeek {
    /// The block, counted from 1. It includes the easier weeks after it.
    pub number: usize,
    pub phase: Phase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// The week that is repeated.
    Development,
    /// Easier weeks before the next block, usually called a pivot.
    Easier,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Workout {
    pub day: Day,
    pub exercises: Vec<PlannedExercise>,
    /// The mobility drills to do after the exercises. They don't depend on the week.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mobility: Vec<Drill>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedExercise {
    pub name: String,
    /// The exercise's suggested reps per set, if it is a known exercise.
    pub rep_range: Option<RepRange>,
    /// Whether these are long sets for strength endurance. Left out if not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_endurance: bool,
    #[serde(flatten)]
    pub prescription: Prescription,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    NoWeeks,
    TooManyWeeks,
    NotOneWeek,
    NothingToFollow,
    NoExercises,
    BlankName,
    NoDays {
        exercise: String,
    },
    DuplicateExercise {
        exercise: String,
    },
    RepsOutsideRange {
        exercise: String,
        range: RepRange,
    },
    TopSetWithoutDay {
        exercise: String,
    },
    EnduranceWithoutDay {
        exercise: String,
    },
    EnduranceWithTopSet {
        exercise: String,
        day: Day,
    },
    NoEndurance {
        exercise: String,
        range: RepRange,
    },
    NoMobilityDays {
        position: Position,
    },
    DuplicatePosition {
        position: Position,
    },
    MobilityOnRestDay {
        position: Position,
        day: Day,
    },
    InvalidTopSetReps,
    InvalidBackoffSets,
    InvalidBackoffDrop,
    DropsetsNotChosen {
        exercise: String,
    },
    BackoffTooHard {
        exercise: String,
        week: usize,
        day: Day,
        needed: u8,
    },
    TopSetOutsideRange {
        exercise: String,
        range: RepRange,
    },
    NoTopSet {
        exercise: String,
        range: RepRange,
    },
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWeeks => write!(f, "Add at least one week."),
            Self::TooManyWeeks => write!(f, "A program can have at most {MAX_WEEKS} weeks."),
            Self::NotOneWeek => write!(
                f,
                "Emerging strategies repeats one week, so give only that one."
            ),
            Self::NothingToFollow => write!(
                f,
                "Emerging strategies follows your top sets to see when progress stops. Pick Moderate, Moderate+, Heavy or Heavy+, and give at least one exercise a top set."
            ),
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
            Self::TopSetWithoutDay { exercise } => write!(
                f,
                "{exercise} has a top set on a day it isn't done. Add the day or remove the top set."
            ),
            Self::NoMobilityDays { position } => {
                write!(f, "Pick at least one day for the {position} mobility.")
            }
            Self::DuplicatePosition { position } => {
                write!(f, "The {position} mobility is listed more than once.")
            }
            Self::MobilityOnRestDay { position, day } => write!(
                f,
                "The {position} mobility is on {day:?}, which has no exercises. Mobility goes after the exercises of a workout."
            ),
            Self::EnduranceWithoutDay { exercise } => write!(
                f,
                "{exercise} has strength endurance on a day it isn't done. Add the day or remove the choice."
            ),
            Self::EnduranceWithTopSet { exercise, day } => write!(
                f,
                "{exercise} can have either a top set or strength endurance on {day:?}, not both."
            ),
            Self::NoEndurance { exercise, range } => write!(
                f,
                "{exercise} can't have strength endurance sets. They have at least {MIN_ENDURANCE_REPS} reps, and it is suggested for {} to {}.",
                range.min(),
                range.max()
            ),
            Self::InvalidBackoffSets => write!(
                f,
                "Backoff sets and dropsets must be from 1 to {MAX_BACKOFF_SETS}."
            ),
            Self::InvalidBackoffDrop => write!(
                f,
                "Backoff sets can be at most {MAX_BACKOFF_DROP}% lighter than the top set."
            ),
            Self::DropsetsNotChosen { exercise } => write!(
                f,
                "Dropsets for {exercise} keep the weight of its volume topset, and their reps follow from it, so neither can be chosen."
            ),
            Self::BackoffTooHard {
                exercise,
                week,
                day,
                needed,
            } => write!(
                f,
                "The backoff sets for {exercise} on {day:?} in week {week} are too hard to finish. Make them at least {needed}% lighter than the top set, or choose fewer reps."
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
        .zip(1..)
        .map(|(&settings, week)| generate_week(settings, week, request, known_exercises))
        .collect::<Result<Vec<_>, _>>()?;
    let block = match request.method {
        Method::PlannedWeeks => None,
        Method::EmergingStrategies => Some(BlockWeek {
            number: 1,
            phase: Phase::Development,
        }),
    };
    let weeks = weeks
        .into_iter()
        .map(|week| Week { block, ..week })
        .collect();
    Ok(Program { weeks })
}

/// Builds an easier week to do once the week in `request` stops working. It has the
/// same exercises and days, with light weights, no top sets, and at most half of the
/// sets.
pub fn generate_easier_week(
    request: &ProgramRequest,
    known_exercises: &HashMap<String, KnownExercise>,
) -> Result<Week, RequestError> {
    let program = generate_program(request, known_exercises)?;
    let light = WeekSettings {
        intensity: Intensity::Light,
        volume: Volume::Low,
    };
    let mut week = generate_week(light, 1, request, known_exercises)?;
    // Both weeks have the same workouts and exercises, in the same order.
    let hard_workouts = program.weeks.iter().take(1).flat_map(|week| &week.workouts);
    for (workout, hard) in week.workouts.iter_mut().zip(hard_workouts) {
        for (exercise, hard) in workout.exercises.iter_mut().zip(&hard.exercises) {
            let work = &hard.prescription;
            let hard_sets = work.sets + u8::from(work.top_set.is_some());
            let sets = &mut exercise.prescription.sets;
            *sets = (*sets).min(hard_sets.div_ceil(2));
        }
    }
    Ok(week)
}

/// Plans the week with the number `week`, counted from 1.
fn generate_week(
    settings: WeekSettings,
    week: usize,
    request: &ProgramRequest,
    known_exercises: &HashMap<String, KnownExercise>,
) -> Result<Week, RequestError> {
    let workouts = training_days(&request.exercises)
        .into_iter()
        .map(|day| {
            let exercises = request
                .exercises
                .iter()
                .filter(|exercise| exercise.days.contains(&day))
                .map(|exercise| {
                    let name = exercise.name.trim();
                    let known = known_exercises.get(name).copied();
                    let rep_range = known.map(|known| known.rep_range);
                    let WeekSettings { intensity, volume } = settings;
                    if exercise.endurance_days.contains(&day)
                        && let Some(reps) = endurance_reps(rep_range)
                    {
                        return Ok(PlannedExercise {
                            name: name.to_owned(),
                            rep_range,
                            is_endurance: true,
                            prescription: prescribe_endurance(volume, reps),
                        });
                    }
                    let top_set = exercise
                        .top_sets
                        .get(&day)
                        .copied()
                        .filter(|_| has_top_sets(intensity, volume));
                    let reps = top_set
                        .and_then(|choice| choice.backoff_reps)
                        .or(exercise.reps);
                    let mut prescription = prescribe(intensity, volume, known, reps);
                    if let Some(choice) = top_set {
                        prescription =
                            add_top_set(prescription, intensity, volume, rep_range, choice);
                        // The calculated drop is trusted to be big enough.
                        if choice.backoff_drop_percent.is_some()
                            && let Some(needed) = drop_needed(&prescription)
                        {
                            return Err(RequestError::BackoffTooHard {
                                exercise: name.to_owned(),
                                week,
                                day,
                                needed,
                            });
                        }
                    }
                    Ok(PlannedExercise {
                        name: name.to_owned(),
                        rep_range,
                        is_endurance: false,
                        prescription,
                    })
                })
                .collect::<Result<_, _>>()?;
            let mobility = request
                .mobility
                .iter()
                .filter(|plan| plan.days.contains(&day))
                .map(|plan| drill(plan.position, plan.step))
                .collect();
            Ok(Workout {
                day,
                exercises,
                mobility,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(Week {
        settings,
        block: None,
        workouts,
    })
}

fn training_days(exercises: &[ExercisePlan]) -> BTreeSet<Day> {
    exercises
        .iter()
        .flat_map(|exercise| exercise.days.iter().copied())
        .collect()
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
        for (day, &choice) in &exercise.top_sets {
            if !exercise.days.contains(day) {
                return Err(RequestError::TopSetWithoutDay {
                    exercise: name.to_owned(),
                });
            }
            validate_top_set(name, choice, rep_range)?;
            validate_reps(name, choice.backoff_reps, rep_range)?;
        }
        validate_reps(name, exercise.reps, rep_range)?;
        validate_endurance(name, exercise, rep_range)?;
    }
    validate_mobility(request)?;
    if request.method == Method::EmergingStrategies {
        let [WeekSettings { intensity, volume }] = request.weeks[..] else {
            return Err(RequestError::NotOneWeek);
        };
        let is_followed = |exercise: &ExercisePlan| !exercise.top_sets.is_empty();
        if !has_top_sets(intensity, volume) || !request.exercises.iter().any(is_followed) {
            return Err(RequestError::NothingToFollow);
        }
    }
    Ok(())
}

/// Checks that each position is planned once, and only on days with exercises.
fn validate_mobility(request: &ProgramRequest) -> Result<(), RequestError> {
    let training_days = training_days(&request.exercises);
    let mut seen = HashSet::new();
    for plan in &request.mobility {
        let position = plan.position;
        if plan.days.is_empty() {
            return Err(RequestError::NoMobilityDays { position });
        }
        if !seen.insert(position) {
            return Err(RequestError::DuplicatePosition { position });
        }
        if let Some(&day) = plan.days.difference(&training_days).next() {
            return Err(RequestError::MobilityOnRestDay { position, day });
        }
    }
    Ok(())
}

/// Checks chosen reps per set, if any, against an exercise's suggested reps.
fn validate_reps(
    exercise: &str,
    chosen_reps: Option<u8>,
    rep_range: Option<RepRange>,
) -> Result<(), RequestError> {
    let range = rep_range.unwrap_or(ANY_CHOSEN_REPS);
    if chosen_reps.is_some_and(|reps| reps > MAX_CHOSEN_REPS || !range.contains(reps)) {
        return Err(RequestError::RepsOutsideRange {
            exercise: exercise.to_owned(),
            range,
        });
    }
    Ok(())
}

/// Checks the strength endurance days, and that the suggested reps allow them.
fn validate_endurance(
    name: &str,
    plan: &ExercisePlan,
    rep_range: Option<RepRange>,
) -> Result<(), RequestError> {
    let exercise = name.to_owned();
    if !plan.endurance_days.is_subset(&plan.days) {
        return Err(RequestError::EnduranceWithoutDay { exercise });
    }
    let has_top_set = |day: &&Day| plan.top_sets.contains_key(day);
    if let Some(&day) = plan.endurance_days.iter().find(has_top_set) {
        return Err(RequestError::EnduranceWithTopSet { exercise, day });
    }
    match rep_range {
        Some(range) if !plan.endurance_days.is_empty() && endurance_reps(rep_range).is_none() => {
            Err(RequestError::NoEndurance { exercise, range })
        }
        _ => Ok(()),
    }
}

/// Checks one day's top set, and that the exercise's suggested reps allow it.
fn validate_top_set(
    exercise: &str,
    choice: TopSetChoice,
    rep_range: Option<RepRange>,
) -> Result<(), RequestError> {
    let TopSetChoice {
        reps: chosen_reps,
        backoff_sets,
        backoff_reps,
        backoff_drop_percent,
    } = choice;
    if choice.is_volume() && (backoff_reps.is_some() || backoff_drop_percent.is_some()) {
        return Err(RequestError::DropsetsNotChosen {
            exercise: exercise.to_owned(),
        });
    }
    if backoff_drop_percent.is_some_and(|drop| drop > MAX_BACKOFF_DROP) {
        return Err(RequestError::InvalidBackoffDrop);
    }
    if backoff_sets.is_some_and(|sets| !(1..=MAX_BACKOFF_SETS).contains(&sets)) {
        return Err(RequestError::InvalidBackoffSets);
    }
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
    use crate::mobility::Step;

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
            method: Method::PlannedWeeks,
            weeks: vec![MODERATE],
            exercises: exercises
                .iter()
                .map(|(name, days)| ExercisePlan {
                    name: (*name).to_owned(),
                    days: days.iter().copied().collect(),
                    reps: None,
                    top_sets: BTreeMap::new(),
                    endurance_days: BTreeSet::new(),
                })
                .collect(),
            mobility: Vec::new(),
        }
    }

    fn top_set(reps: Option<u8>) -> TopSetChoice {
        TopSetChoice {
            reps,
            ..TopSetChoice::default()
        }
    }

    fn mobility(position: Position, days: &[Day]) -> MobilityPlan {
        MobilityPlan {
            position,
            step: Step::Assisted,
            days: days.iter().copied().collect(),
        }
    }

    #[test]
    fn mobility_follows_the_exercises_on_its_days() {
        let mut request = request(&[("Squat", &[Day::Monday, Day::Friday])]);
        request.mobility = vec![
            mobility(Position::Overhead, &[Day::Friday]),
            mobility(Position::Ankles, &[Day::Monday, Day::Friday]),
        ];
        let positions = |week: &Week| -> Vec<Vec<Position>> {
            let of = |workout: &Workout| workout.mobility.iter().map(|d| d.position).collect();
            week.workouts.iter().map(of).collect()
        };
        let expected = [
            vec![Position::Ankles],
            vec![Position::Overhead, Position::Ankles],
        ];

        let program = generate_program(&request, &HashMap::new()).unwrap();
        assert_eq!(positions(&program.weeks[0]), expected);
        // Easier weeks have less lifting, but the same mobility.
        let easier = generate_easier_week(&request, &HashMap::new()).unwrap();
        assert_eq!(positions(&easier), expected);
    }

    #[test]
    fn refuses_mobility_that_does_not_fit() {
        let refusal = |mobility: Vec<MobilityPlan>| {
            let request = ProgramRequest {
                mobility,
                ..request(&[("Squat", &[Day::Monday])])
            };
            generate_program(&request, &HashMap::new()).unwrap_err()
        };
        let position = Position::Ankles;
        assert_eq!(
            refusal(vec![mobility(position, &[])]),
            RequestError::NoMobilityDays { position }
        );
        assert_eq!(
            refusal(vec![mobility(position, &[Day::Monday, Day::Sunday])]),
            RequestError::MobilityOnRestDay {
                position,
                day: Day::Sunday
            }
        );
        assert_eq!(
            refusal(vec![mobility(position, &[Day::Monday]); 2]),
            RequestError::DuplicatePosition { position }
        );
    }

    #[test]
    fn endurance_days_have_long_sets_in_every_week() {
        let mut request = request(&[
            ("Leg press", &[Day::Monday, Day::Friday]),
            ("Sled", &[Day::Friday]),
        ]);
        request.weeks = vec![MODERATE, HEAVY];
        request.exercises[0].endurance_days = [Day::Friday].into();
        // Ignored on that day.
        request.exercises[0].reps = Some(8);
        request.exercises[1].endurance_days = [Day::Friday].into();
        let list = HashMap::from([("Leg press".to_owned(), known(Goal::Bodybuilding, 8, 25))]);

        let program = generate_program(&request, &list).unwrap();

        for (week, sets) in program.weeks.iter().zip([3, 2]) {
            let monday = &week.workouts[0].exercises[0];
            assert!(!monday.is_endurance);
            assert_eq!(monday.prescription.reps, Some(8));
            for (exercise, most) in week.workouts[1].exercises.iter().zip([25, 20]) {
                assert!(exercise.is_endurance);
                let work = &exercise.prescription;
                assert_eq!(
                    (work.sets, work.reps, work.percent_of_one_rep_max),
                    (sets, None, None)
                );
                assert_eq!(work.flexible_reps, RepRange::new(15, most).ok());
            }
        }
    }

    #[test]
    fn explains_why_a_day_cannot_be_for_endurance() {
        let list = HashMap::from([
            ("Leg press".to_owned(), known(Goal::Bodybuilding, 8, 20)),
            ("Back squat".to_owned(), known(Goal::GeneralStrength, 1, 12)),
        ]);
        let error = |name: &str, day, top_sets: BTreeMap<_, _>| {
            let mut request = request(&[(name, &[Day::Monday])]);
            request.exercises[0].endurance_days = [day].into();
            request.exercises[0].top_sets = top_sets;
            generate_program(&request, &list).unwrap_err().to_string()
        };

        assert_eq!(
            error("Back squat", Day::Monday, BTreeMap::new()),
            "Back squat can't have strength endurance sets. They have at least 15 reps, and it is suggested for 1 to 12."
        );
        assert_eq!(
            error("Leg press", Day::Friday, BTreeMap::new()),
            "Leg press has strength endurance on a day it isn't done. Add the day or remove the choice."
        );
        assert_eq!(
            error(
                "Leg press",
                Day::Monday,
                [(Day::Monday, top_set(Some(8)))].into()
            ),
            "Leg press can have either a top set or strength endurance on Monday, not both."
        );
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
            Some(top_set(Some(8))),
            Some(top_set(Some(2))),
            Some(top_set(None)),
            None,
        ];
        for (exercise, choice) in request.exercises.iter_mut().zip(choices) {
            exercise.top_sets = choice
                .map(|choice| (Day::Monday, choice))
                .into_iter()
                .collect();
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
    fn each_day_has_its_own_top_set() {
        let days = [Day::Monday, Day::Wednesday, Day::Friday, Day::Saturday];
        let mut request = request(&[("Squat", &days)]);
        let choice = |reps, backoff_sets| TopSetChoice {
            reps,
            backoff_sets,
            ..TopSetChoice::default()
        };
        request.exercises[0].top_sets = BTreeMap::from([
            (Day::Monday, choice(Some(8), Some(3))),
            (Day::Wednesday, choice(Some(1), Some(7))),
            (Day::Friday, choice(None, None)),
        ]);

        let program = generate_program(&request, &HashMap::new()).unwrap();

        let work: Vec<(Day, Option<u8>, u8)> = program.weeks[0]
            .workouts
            .iter()
            .map(|workout| {
                let work = workout.exercises[0].prescription;
                (
                    workout.day,
                    work.top_set.map(|top_set| top_set.reps),
                    work.sets,
                )
            })
            .collect();
        assert_eq!(
            work,
            [
                (Day::Monday, Some(8), 3),
                (Day::Wednesday, Some(1), 7),
                (Day::Friday, Some(3), 5),
                (Day::Saturday, None, 6),
            ]
        );
    }

    #[test]
    fn each_day_has_its_own_backoff_reps() {
        let days = [Day::Monday, Day::Wednesday, Day::Friday];
        let mut request = request(&[("Squat", &days)]);
        let choice = |backoff_reps| TopSetChoice {
            reps: Some(1),
            backoff_reps,
            ..TopSetChoice::default()
        };
        request.exercises[0].reps = Some(4);
        request.exercises[0].top_sets = BTreeMap::from([
            (Day::Monday, choice(Some(2))),
            (Day::Wednesday, choice(None)),
        ]);
        let light = WeekSettings {
            intensity: Intensity::Light,
            volume: Volume::Medium,
        };
        request.weeks = vec![MODERATE, light];

        let program = generate_program(&request, &HashMap::new()).unwrap();

        let work = |week: usize| -> Vec<Prescription> {
            let workouts = program.weeks[week].workouts.iter();
            workouts
                .map(|workout| workout.exercises[0].prescription)
                .collect()
        };
        let WeekSettings { intensity, volume } = MODERATE;
        for (work, reps) in work(0).iter().zip([2, 4, 4]) {
            let usual = prescribe(intensity, volume, None, Some(reps));
            assert_eq!(work.reps, Some(reps));
            assert_eq!(work.percent_of_one_rep_max, usual.percent_of_one_rep_max);
        }
        // Weeks without top sets have no backoff sets, so every day is the same.
        let usual = prescribe(light.intensity, light.volume, None, Some(4));
        assert_eq!(work(1), [usual; 3]);
    }

    #[test]
    fn backoff_reps_must_suit_the_exercise_and_top_set() {
        let snatch = known(Goal::Competition, 1, 3);
        let known_exercises = HashMap::from([("Snatch".to_owned(), snatch)]);
        let result = |name: &str, reps, backoff_reps| {
            let mut request = request(&[(name, &[Day::Monday])]);
            let choice = TopSetChoice {
                reps,
                backoff_reps: Some(backoff_reps),
                ..TopSetChoice::default()
            };
            request.exercises[0].top_sets = BTreeMap::from([(Day::Monday, choice)]);
            generate_program(&request, &known_exercises).map(|_| ())
        };
        let outside = |name: &str, range| {
            Err(RequestError::RepsOutsideRange {
                exercise: name.to_owned(),
                range,
            })
        };
        assert_eq!(result("Snatch", Some(1), 3), Ok(()));
        assert_eq!(
            result("Snatch", Some(1), 4),
            outside("Snatch", snatch.rep_range)
        );
        assert_eq!(result("Squat", None, 12), Ok(()));
        for reps in [0, 13] {
            assert_eq!(
                result("Squat", None, reps),
                outside("Squat", ANY_CHOSEN_REPS)
            );
        }
        let exercise = "Squat".to_owned();
        assert_eq!(
            result("Squat", Some(8), 5),
            Err(RequestError::DropsetsNotChosen { exercise })
        );
    }

    #[test]
    fn chosen_drops_must_leave_backoff_sets_possible() {
        let result = |reps, backoff_reps, drop| {
            let mut request = request(&[("Squat", &[Day::Monday])]);
            let choice = TopSetChoice {
                reps,
                backoff_reps,
                backoff_drop_percent: Some(drop),
                ..TopSetChoice::default()
            };
            request.exercises[0].top_sets = BTreeMap::from([(Day::Monday, choice)]);
            // Auto gives a top set of three in the first week and one in the second.
            request.weeks = vec![MODERATE, HEAVY];
            generate_program(&request, &HashMap::new()).map(|_| ())
        };
        let too_hard = |week, needed| {
            Err(RequestError::BackoffTooHard {
                exercise: "Squat".to_owned(),
                week,
                day: Day::Monday,
                needed,
            })
        };
        assert_eq!(result(Some(5), Some(5), 0), Ok(()));
        assert_eq!(result(Some(1), Some(5), 5), too_hard(1, 7));
        assert_eq!(result(Some(1), Some(5), 7), Ok(()));
        assert_eq!(result(None, Some(4), 0), too_hard(2, 5));
        assert_eq!(
            result(Some(1), None, MAX_BACKOFF_DROP + 1),
            Err(RequestError::InvalidBackoffDrop)
        );
        let exercise = "Squat".to_owned();
        assert_eq!(
            result(Some(8), None, 5),
            Err(RequestError::DropsetsNotChosen { exercise })
        );
    }

    #[test]
    fn rejects_top_sets_that_cannot_be_done() {
        let result = |day, backoff_sets| {
            let mut request = request(&[("Squat", &[Day::Monday])]);
            let reps = Some(5);
            request.exercises[0].top_sets = BTreeMap::from([(
                day,
                TopSetChoice {
                    reps,
                    backoff_sets,
                    ..TopSetChoice::default()
                },
            )]);
            generate_program(&request, &HashMap::new()).map(|_| ())
        };
        for sets in [1, MAX_BACKOFF_SETS] {
            assert_eq!(result(Day::Monday, Some(sets)), Ok(()));
        }
        for sets in [0, MAX_BACKOFF_SETS + 1] {
            let invalid = Err(RequestError::InvalidBackoffSets);
            assert_eq!(result(Day::Monday, Some(sets)), invalid);
        }
        let exercise = "Squat".to_owned();
        assert_eq!(
            result(Day::Friday, None),
            Err(RequestError::TopSetWithoutDay { exercise })
        );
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
            request.exercises[0].top_sets = BTreeMap::from([(Day::Monday, top_set(reps))]);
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

    /// A heavy week with a top set for squats, to repeat.
    fn emerging() -> ProgramRequest {
        let mut request = request(&[("Squat", &[Day::Monday]), ("Curl", &[Day::Monday])]);
        request.method = Method::EmergingStrategies;
        request.weeks = vec![HEAVY];
        request.exercises[0]
            .top_sets
            .insert(Day::Monday, top_set(Some(1)));
        request
    }

    #[test]
    fn emerging_strategies_starts_with_the_week_to_repeat() {
        let program = generate_program(&emerging(), &HashMap::new()).unwrap();
        assert_eq!(program.weeks.len(), 1);
        assert_eq!(
            program.weeks[0].block,
            Some(BlockWeek {
                number: 1,
                phase: Phase::Development
            })
        );
    }

    #[test]
    fn emerging_strategies_needs_one_week_with_a_top_set() {
        let refused = |change: fn(&mut ProgramRequest)| {
            let mut request = emerging();
            change(&mut request);
            generate_program(&request, &HashMap::new()).unwrap_err()
        };
        assert_eq!(
            refused(|request| request.weeks.push(HEAVY)),
            RequestError::NotOneWeek
        );
        assert_eq!(
            refused(|request| request.weeks[0].intensity = Intensity::Light),
            RequestError::NothingToFollow
        );
        assert_eq!(
            refused(|request| request.exercises[0].top_sets.clear()),
            RequestError::NothingToFollow
        );
    }

    #[test]
    fn an_easier_week_is_light_and_has_at_most_half_of_the_sets() {
        let known = HashMap::from([("Curl".to_owned(), known(Goal::Bodybuilding, 8, 20))]);
        let request = emerging();
        let work = |week: &Week| -> Vec<_> {
            week.workouts[0]
                .exercises
                .iter()
                .map(|exercise| exercise.prescription)
                .map(|work| {
                    (
                        work.top_set.is_some(),
                        work.sets,
                        work.percent_of_one_rep_max,
                    )
                })
                .collect()
        };
        let hard = &generate_program(&request, &known).unwrap().weeks[0];
        assert_eq!(work(hard), [(true, 4, Some(86)), (false, 2, None)]);
        let easy = generate_easier_week(&request, &known).unwrap();
        assert_eq!(work(&easy), [(false, 3, Some(65)), (false, 1, None)]);
    }
}
