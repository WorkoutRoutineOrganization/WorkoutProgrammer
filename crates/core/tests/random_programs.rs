//! Makes thousands of random programs, and checks that the rules in the README hold for
//! each of them. When one doesn't, the failure shows the smallest program that breaks it.
//!
//! The expected numbers are typed in from the README and are not taken from the code under
//! test.

mod random;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Debug;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::{Index, select, subsequence};
use proptest::test_runner::TestCaseResult;
use random::{DAYS, Lift, config, week, week_has_top_sets};
use workout_core::{
    Day, ExercisePlan, Goal, Intensity, KnownExercise, Method, MobilityPlan, Phase,
    PlannedExercise, Position, Program, ProgramRequest, RepRange, RequestError, Step, TopSetChoice,
    Volume, WeekSettings, drill, generate_easier_week, generate_program, prescribe,
};

type KnownExercises = HashMap<String, KnownExercise>;

/// The most a person can usually lift for 1 to 14 reps, as a percentage of the 1RM.
const HARDEST_PERCENT: [u8; 14] = [98, 95, 93, 91, 88, 86, 84, 82, 80, 78, 76, 74, 72, 71];

fn hardest_percent(reps: u8) -> u8 {
    HARDEST_PERCENT[usize::from(reps) - 1]
}

/// The total reps for one exercise in one workout, for low, medium and high volume.
fn total_reps(intensity: Intensity) -> [u8; 3] {
    match intensity {
        Intensity::Max | Intensity::HeavyPlus => [4, 7, 10],
        Intensity::Heavy => [10, 15, 20],
        Intensity::ModeratePlus | Intensity::Moderate => [12, 18, 24],
        Intensity::LightPlus | Intensity::Light => [18, 24, 30],
    }
}

/// The most reps per set, unless others are chosen.
fn most_reps_per_set(intensity: Intensity) -> u8 {
    match intensity {
        Intensity::Max => 1,
        Intensity::HeavyPlus => 2,
        Intensity::Heavy => 4,
        _ => 6,
    }
}

fn is_heavy(intensity: Intensity) -> bool {
    matches!(
        intensity,
        Intensity::Max | Intensity::HeavyPlus | Intensity::Heavy
    )
}

/// Whether an exercise gets sets without an exact number of reps: because it needs more
/// reps than the week has, or to build muscle in a high-volume week that isn't heavy.
fn needs_long_sets(week: WeekSettings, suggested: RepRange) -> bool {
    let builds_muscle =
        week.volume == Volume::High && !is_heavy(week.intensity) && suggested.max() >= 10;
    suggested.min() > most_reps_per_set(week.intensity) || builds_muscle
}

/// One of three numbers, for low, medium and high volume.
fn by_volume(volume: Volume, [low, medium, high]: [u8; 3]) -> u8 {
    match volume {
        Volume::Low => low,
        Volume::Medium => medium,
        Volume::High => high,
    }
}

/// Anything the exercise list can say about an exercise.
fn known_exercise() -> impl Strategy<Value = KnownExercise> {
    let usual = |goal: Goal| Just(goal.rep_range()).boxed();
    let unusual = |goal| {
        let most = if goal == Goal::GeneralStrength {
            12
        } else {
            100
        };
        let (min, extra) = (1..=20_u8, prop_oneof![4 => 0..=12_u8, 1 => 0..=99_u8]);
        (min, extra)
            .prop_map(move |(min, extra)| {
                let min = min.min(most);
                RepRange::new(min, (min + extra).min(most)).unwrap()
            })
            .boxed()
    };
    select(Goal::ALL.to_vec()).prop_flat_map(move |goal| {
        prop_oneof![usual(goal), unusual(goal)]
            .prop_map(move |rep_range| KnownExercise { goal, rep_range })
    })
}

/// From one to five exercises. Some aren't in the exercise list.
fn lifts() -> impl Strategy<Value = Vec<Lift>> {
    vec(proptest::option::weighted(0.8, known_exercise()), 1..=5).prop_map(|all_known| {
        let lift = |(known, number)| Lift {
            name: format!("Lift {number}"),
            known,
        };
        all_known.into_iter().zip(1..).map(lift).collect()
    })
}

/// A request that follows every rule, with what is known about its exercises.
fn request() -> impl Strategy<Value = (ProgramRequest, KnownExercises)> {
    lifts().prop_flat_map(|lifts| {
        let known: KnownExercises = lifts
            .iter()
            .filter_map(|lift| Some((lift.name.clone(), lift.known?)))
            .collect();
        let weeks = prop_oneof![30 => vec(week(), 1..=4), 1 => vec(week(), 52)];
        (random::request(lifts, weeks), Just(known))
    })
}

/// Generates the program. Each chosen drop that is refused is raised to what the error
/// says, which has to be the smallest one that works.
fn generate(
    request: &mut ProgramRequest,
    known: &KnownExercises,
) -> Result<Program, TestCaseError> {
    loop {
        let (name, refused_day, needed) = match generate_program(request, known) {
            Ok(program) => return Ok(program),
            Err(RequestError::BackoffTooHard {
                exercise,
                day,
                needed,
                ..
            }) => (exercise, day, needed),
            Err(error) => return Err(TestCaseError::fail(format!("Refused: {error:?}"))),
        };
        let is_refused = |plan: &&mut ExercisePlan| plan.name.trim() == name;
        let plan = request.exercises.iter_mut().find(is_refused).unwrap();
        let choice = plan.top_sets.get_mut(&refused_day).unwrap();
        prop_assert!(choice.backoff_drop_percent.unwrap() < needed);

        choice.backoff_drop_percent = Some(needed - 1);
        let refused_again = matches!(
            generate_program(request, known),
            Err(RequestError::BackoffTooHard { exercise, day, needed: same, .. })
                if (exercise.as_str(), day, same) == (name.as_str(), refused_day, needed)
        );
        prop_assert!(refused_again, "{name} could drop less than {needed}%");

        let is_refused = |plan: &&mut ExercisePlan| plan.name.trim() == name;
        let plan = request.exercises.iter_mut().find(is_refused).unwrap();
        let choice = plan.top_sets.get_mut(&refused_day).unwrap();
        choice.backoff_drop_percent = Some(needed);
    }
}

/// Calls `check` for every exercise in every workout, with the settings it came from.
fn for_each_exercise(
    request: &ProgramRequest,
    program: &Program,
    mut check: impl FnMut(WeekSettings, Day, &ExercisePlan, &PlannedExercise) -> TestCaseResult,
) -> TestCaseResult {
    for week in &program.weeks {
        for workout in &week.workouts {
            for exercise in &workout.exercises {
                let is_same = |plan: &&ExercisePlan| plan.name.trim() == exercise.name;
                let plan = request.exercises.iter().find(is_same).unwrap();
                check(week.settings, workout.day, plan, exercise)?;
            }
        }
    }
    Ok(())
}

/// The top set chosen for a day, in weeks that have them.
fn chosen_top_set(week: WeekSettings, day: Day, plan: &ExercisePlan) -> Option<TopSetChoice> {
    let choice = plan.top_sets.get(&day).copied();
    choice.filter(|_| week_has_top_sets(week))
}

/// The same program with one thing changed.
fn changed(request: &ProgramRequest, change: impl FnOnce(&mut ProgramRequest)) -> ProgramRequest {
    let mut request = request.clone();
    change(&mut request);
    request
}

proptest! {
    #![proptest_config(config(2000))]

    #[test]
    fn a_program_has_what_was_asked_for((mut request, known) in request()) {
        let program = generate(&mut request, &known)?;

        let settings: Vec<_> = program.weeks.iter().map(|week| week.settings).collect();
        prop_assert_eq!(&settings, &request.weeks);
        for week in &program.weeks {
            let block = week.block.map(|block| (block.number, block.phase));
            let expected = match request.method {
                Method::PlannedWeeks => None,
                Method::EmergingStrategies => Some((1, Phase::Development)),
            };
            prop_assert_eq!(block, expected);

            let workouts: Vec<_> = week
                .workouts
                .iter()
                .map(|workout| {
                    let names: Vec<_> = workout.exercises.iter().map(|e| e.name.as_str()).collect();
                    (workout.day, names, workout.mobility.clone())
                })
                .collect();
            let expected: Vec<_> = DAYS
                .into_iter()
                .map(|day| {
                    let exercises = request.exercises.iter().filter(|plan| plan.days.contains(&day));
                    let mobility = request.mobility.iter().filter(|plan| plan.days.contains(&day));
                    (
                        day,
                        exercises.map(|plan| plan.name.trim()).collect::<Vec<_>>(),
                        mobility.map(|plan| drill(plan.position, plan.step)).collect::<Vec<_>>(),
                    )
                })
                .filter(|(_, names, _)| !names.is_empty())
                .collect();
            prop_assert_eq!(workouts, expected);
        }
        for_each_exercise(&request, &program, |_, day, plan, exercise| {
            let range = known.get(&exercise.name).map(|known| known.rep_range);
            prop_assert_eq!(exercise.rep_range, range);
            prop_assert_eq!(exercise.is_endurance, plan.endurance_days.contains(&day));
            Ok(())
        })?;
    }

    #[test]
    fn sets_without_a_top_set_stay_within_every_limit((mut request, known) in request()) {
        let program = generate(&mut request, &known)?;
        for_each_exercise(&request, &program, |week, day, plan, exercise| {
            if exercise.is_endurance || chosen_top_set(week, day, plan).is_some() {
                return Ok(());
            }
            let work = exercise.prescription;
            let known = known.get(&exercise.name);
            prop_assert_eq!(work.top_set, None);
            // Max weeks stay at singles.
            let chosen_reps = plan.reps.filter(|_| week.intensity != Intensity::Max);

            if let Some(range) = work.flexible_reps {
                prop_assert_eq!((work.reps, work.percent_of_one_rep_max), (None, None));
                prop_assert_eq!(chosen_reps, None);
                prop_assert_eq!(work.sets, by_volume(week.volume, [2, 3, 4]));
                let suggested = known.unwrap().rep_range;
                prop_assert!(suggested.contains(range.min()) && suggested.contains(range.max()));
                prop_assert!(needs_long_sets(week, suggested));
                return Ok(());
            }
            if let (Some(known), None) = (known, chosen_reps) {
                prop_assert!(!needs_long_sets(week, known.rep_range));
            }

            let (reps, percent) = (work.reps.unwrap(), work.percent_of_one_rep_max.unwrap());
            prop_assert!((1..=12).contains(&reps));
            prop_assert!(known.is_none_or(|known| known.rep_range.contains(reps)));
            if let Some(chosen) = chosen_reps {
                prop_assert_eq!(reps, chosen);
            }
            if week.intensity == Intensity::Max {
                prop_assert_eq!(reps, 1);
            }
            let totals = total_reps(week.intensity);
            let (wanted, most) = (by_volume(week.volume, totals), totals[2]);
            prop_assert!((1..=10).contains(&work.sets));
            prop_assert!(work.sets == 1 || work.sets * reps <= most);
            let is_competition = known.is_some_and(|known| known.goal == Goal::Competition);
            if is_competition && !is_heavy(week.intensity) {
                // Competition lifts with unusually long sets can reach the maximum.
                let sets = by_volume(week.volume, [4, 5, 6]).min(most / reps).max(1);
                prop_assert_eq!(work.sets, sets);
            } else {
                // It reaches the total, unless one more set would be too much.
                let is_full = work.sets == 10 || (work.sets + 1) * reps > most;
                prop_assert!(work.sets * reps >= wanted || is_full);
            }
            // Only Max weeks are as heavy as a person can lift.
            prop_assert!(percent >= 45);
            prop_assert!(percent < hardest_percent(reps) || week.intensity == Intensity::Max);
            Ok(())
        })?;
    }

    #[test]
    fn heavy_top_sets_leave_backoff_sets_that_can_be_finished((mut request, known) in request()) {
        let program = generate(&mut request, &known)?;
        for_each_exercise(&request, &program, |week, day, plan, exercise| {
            let work = exercise.prescription;
            let Some(choice) = chosen_top_set(week, day, plan) else {
                prop_assert_eq!(work.top_set, None);
                return Ok(());
            };
            let top = work.top_set.unwrap();
            if top.reps > 5 {
                return Ok(());
            }
            let suggested = known.get(&exercise.name).map(|known| known.rep_range);
            let auto = match (week.intensity, week.volume) {
                (Intensity::HeavyPlus | Intensity::Heavy, _) => 1,
                (_, Volume::High) => 5,
                _ => 3,
            };
            let auto = suggested.map_or(auto, |range| auto.clamp(range.min(), range.max()));
            prop_assert_eq!(top.reps, choice.reps.unwrap_or(auto));
            prop_assert_eq!(top.rpe, 8);
            prop_assert_eq!(top.percent_of_one_rep_max, hardest_percent(top.reps + 2));

            let chosen_reps = choice.backoff_reps.or(plan.reps);
            if chosen_reps.is_some() {
                prop_assert_eq!(work.reps, chosen_reps);
            }
            match choice.backoff_sets {
                Some(sets) => prop_assert_eq!(work.sets, sets),
                None => prop_assert!((1..=10).contains(&work.sets)),
            }
            // The top set's reps count toward the total of the same work without one, but
            // at least one set stays. Heavy+ weeks have so few reps that they can differ.
            if choice.backoff_sets.is_none() && week.intensity != Intensity::HeavyPlus {
                let known = known.get(&exercise.name).copied();
                let without = prescribe(week.intensity, week.volume, known, chosen_reps);
                let reps = work.reps.or(work.flexible_reps.map(RepRange::min)).unwrap();
                let total = (without.sets * reps).saturating_sub(top.reps);
                prop_assert_eq!(work.sets, (total / reps).max(1));
            }
            match (choice.backoff_drop_percent, top.backoff_drop_percent) {
                (Some(chosen), drop) => prop_assert_eq!(drop, Some(chosen)),
                (None, Some(drop)) => prop_assert!((5..=50).contains(&drop)),
                // Sets that are too long on average for a percentage.
                (None, None) => {
                    let range = work.flexible_reps.unwrap();
                    prop_assert!((range.min() + range.max()) / 2 > 10);
                }
            }

            let Some(drop) = top.backoff_drop_percent else { return Ok(()) };
            let lighter = f64::from(top.percent_of_one_rep_max) * (1.0 - f64::from(drop) / 100.0);
            let least_reps = work.reps.or(work.flexible_reps.map(RepRange::min)).unwrap();
            prop_assert!(lighter.round() <= f64::from(hardest_percent(least_reps + 1)));
            let expected = work.reps.map(|_| lighter.round() as u8);
            prop_assert_eq!(work.percent_of_one_rep_max, expected);
            Ok(())
        })?;
    }

    #[test]
    fn dropsets_follow_from_their_volume_top_set((mut request, known) in request()) {
        let program = generate(&mut request, &known)?;
        for_each_exercise(&request, &program, |week, day, plan, exercise| {
            let choice = chosen_top_set(week, day, plan).unwrap_or_default();
            let Some(reps) = choice.reps.filter(|&reps| reps > 5) else { return Ok(()) };
            let work = exercise.prescription;
            let top = work.top_set.unwrap();
            prop_assert_eq!((top.reps, top.rpe), (reps, 9));
            prop_assert_eq!(top.percent_of_one_rep_max, hardest_percent(reps + 1));
            prop_assert_eq!(work.percent_of_one_rep_max, Some(hardest_percent(reps + 1)));
            prop_assert_eq!(top.backoff_drop_percent, Some(0));
            prop_assert_eq!(work.flexible_reps, None);
            let usual_sets = by_volume(week.volume, [4, 5, 6]);
            prop_assert_eq!(work.sets, choice.backoff_sets.unwrap_or(usual_sets));
            let dropset = work.reps.unwrap();
            prop_assert!(dropset * 2 >= reps && dropset * 3 <= reps * 2);
            Ok(())
        })?;
    }

    #[test]
    fn only_volume_changes_strength_endurance((mut request, known) in request()) {
        let program = generate(&mut request, &known)?;
        for_each_exercise(&request, &program, |week, _, _, exercise| {
            if !exercise.is_endurance {
                return Ok(());
            }
            let work = exercise.prescription;
            let known = known.get(&exercise.name);
            let (min, max) = known.map_or((15, 20), |known| {
                (known.rep_range.min().max(15), known.rep_range.max())
            });
            prop_assert_eq!(work.sets, by_volume(week.volume, [2, 3, 4]));
            prop_assert_eq!(work.flexible_reps, RepRange::new(min, max).ok());
            prop_assert_eq!((work.top_set, work.reps, work.percent_of_one_rep_max), (None, None, None));
            Ok(())
        })?;
    }

    #[test]
    fn weeks_and_exercises_do_not_change_each_other(
        (mut request, known) in request(),
        week in any::<Index>(),
        exercise in any::<Index>(),
    ) {
        let program = generate(&mut request, &known)?;
        let week = week.index(request.weeks.len());
        let plan = exercise.get(&request.exercises).clone();
        let alone = changed(&request, |request| {
            request.method = Method::PlannedWeeks;
            request.weeks = vec![request.weeks[week]];
            request.exercises = vec![plan.clone()];
            request.mobility.clear();
        });
        let alone = generate_program(&alone, &known).unwrap();

        let together = program.weeks[week].workouts.iter().flat_map(|workout| {
            let same = workout.exercises.iter().filter(|e| e.name == plan.name.trim());
            same.map(|exercise| (workout.day, exercise))
        });
        let alone = alone.weeks[0].workouts.iter().map(|workout| (workout.day, &workout.exercises[0]));
        prop_assert!(together.eq(alone));
    }

    /// A set without an exact number of reps counts at the bottom of its range.
    #[test]
    fn more_volume_never_means_fewer_reps((mut request, known) in request()) {
        generate(&mut request, &known)?;
        // The method allows only one week, and every drop has to suit all three.
        request.method = Method::PlannedWeeks;
        let intensity = request.weeks[0].intensity;
        request.weeks = [Volume::Low, Volume::Medium, Volume::High]
            .map(|volume| WeekSettings { intensity, volume })
            .into();
        let program = generate(&mut request, &known)?;

        let mut totals: BTreeMap<(String, Day), Vec<u16>> = BTreeMap::new();
        for_each_exercise(&request, &program, |_, day, _, exercise| {
            let work = exercise.prescription;
            let reps = work.reps.or(work.flexible_reps.map(RepRange::min)).unwrap();
            let top_reps = work.top_set.map_or(0, |top| top.reps);
            let total = u16::from(work.sets) * u16::from(reps) + u16::from(top_reps);
            totals.entry((exercise.name.clone(), day)).or_default().push(total);
            Ok(())
        })?;
        for (place, totals) in totals {
            prop_assert!(totals.is_sorted(), "{:?}: {:?}", place, totals);
        }
    }

    #[test]
    fn an_easier_week_is_the_same_week_with_less_work((mut request, known) in request()) {
        let program = generate(&mut request, &known)?;
        let easier = generate_easier_week(&request, &known).unwrap();
        let light = WeekSettings { intensity: Intensity::Light, volume: Volume::Low };
        prop_assert_eq!(easier.settings, light);

        let hard = &program.weeks[0];
        prop_assert_eq!(easier.workouts.len(), hard.workouts.len());
        for (easier, hard) in easier.workouts.iter().zip(&hard.workouts) {
            prop_assert_eq!(easier.day, hard.day);
            prop_assert_eq!(&easier.mobility, &hard.mobility);
            prop_assert_eq!(easier.exercises.len(), hard.exercises.len());
            for (easier, hard) in easier.exercises.iter().zip(&hard.exercises) {
                prop_assert_eq!(&easier.name, &hard.name);
                prop_assert_eq!(easier.is_endurance, hard.is_endurance);
                let hard = hard.prescription;
                let hard_sets = hard.sets + u8::from(hard.top_set.is_some());
                prop_assert_eq!(easier.prescription.top_set, None);
                prop_assert!(easier.prescription.sets >= 1);
                prop_assert!(easier.prescription.sets <= hard_sets.div_ceil(2));
            }
        }
    }
}

/// One thing that is wrong with a request, and the name of the error for it.
type Mistake = (fn(&mut ProgramRequest), &'static str);

/// Mistakes in the program as a whole. Each works on any request without other mistakes.
const PROGRAM_MISTAKES: [Mistake; 9] = [
    (|request| request.weeks.clear(), "NoWeeks"),
    (
        |request| {
            request.method = Method::PlannedWeeks;
            request.weeks = vec![request.weeks[0]; 53];
        },
        "TooManyWeeks",
    ),
    (|request| request.exercises.clear(), "NoExercises"),
    (
        |request| {
            let copy = request.exercises[0].clone();
            let name = format!("  {} ", copy.name.to_uppercase());
            request.exercises.push(ExercisePlan { name, ..copy });
        },
        "DuplicateExercise",
    ),
    (
        |request| {
            request.method = Method::EmergingStrategies;
            request.weeks = vec![request.weeks[0]; 2];
        },
        "NotOneWeek",
    ),
    (
        |request| {
            request.method = Method::EmergingStrategies;
            request.weeks.truncate(1);
            request.weeks[0].intensity = Intensity::Light;
        },
        "NothingToFollow",
    ),
    (
        |request| {
            request.method = Method::EmergingStrategies;
            request.weeks.truncate(1);
            request.weeks[0].intensity = Intensity::Heavy;
            for plan in &mut request.exercises {
                plan.top_sets.clear();
            }
        },
        "NothingToFollow",
    ),
    (
        |request| request.mobility = vec![ankles([])],
        "NoMobilityDays",
    ),
    (
        |request| {
            let day = *request.exercises[0].days.first().unwrap();
            request.mobility = vec![ankles([day]), ankles([day])];
        },
        "DuplicatePosition",
    ),
];

fn ankles<const N: usize>(days: [Day; N]) -> MobilityPlan {
    MobilityPlan {
        position: Position::Ankles,
        step: Step::Assisted,
        days: days.into(),
    }
}

/// The name of an error, without its details.
fn kind(error: &impl Debug) -> String {
    let name = format!("{error:?}");
    name.chars().take_while(|c| c.is_alphanumeric()).collect()
}

/// Every mistake that [`wrong_exercise`] makes.
const EXERCISE_MISTAKES: [&str; 18] = [
    "blank name",
    "no days",
    "reps that no exercise can have",
    "too many reps for this exercise",
    "too few reps for this exercise",
    "backoff reps that no exercise can have",
    "top set on a rest day",
    "endurance on a rest day",
    "endurance and a top set",
    "endurance with a short range",
    "top set reps that no exercise can have",
    "wrong number of backoff sets",
    "too big a drop",
    "chosen dropset reps",
    "chosen dropset weight",
    "volume top set with a short range",
    "auto with a long range",
    "top set with a very long range",
];

/// An exercise with one mistake, its suggested reps, and the name of the error for it.
fn wrong_exercise() -> impl Strategy<Value = (ExercisePlan, RepRange, &'static str)> {
    let too_many = |most: u8| prop_oneof![Just(most + 1), most + 1..=u8::MAX];
    let none_or_too_many = move |most: u8| prop_oneof![Just(0), too_many(most)];
    (
        select(EXERCISE_MISTAKES.to_vec()),
        // Not all seven, because some mistakes need a rest day.
        subsequence(DAYS.to_vec(), 1..=6),
        (none_or_too_many(12), none_or_too_many(10), too_many(50)),
        (6..=12_u8, 1..=14_u8, 13..=100_u8),
    )
        .prop_map(|(mistake, days, wrong, (volume_reps, short, long))| {
            let (wrong_reps, wrong_sets, wrong_drop) = wrong;
            let (day, rest_day) = (days[0], DAYS.into_iter().find(|day| !days.contains(day)));
            let range = |min, max| RepRange::new(min, max).unwrap();
            let strength = range(1, 12);
            let mut plan = ExercisePlan {
                name: "Wrong lift".to_owned(),
                days: days.into_iter().collect(),
                reps: None,
                top_sets: BTreeMap::new(),
                endurance_days: BTreeSet::new(),
            };
            let mut top_set = TopSetChoice::default();
            let (range, error) = match mistake {
                "blank name" => {
                    plan.name = "  ".to_owned();
                    return (plan, strength, "BlankName");
                }
                "no days" => {
                    plan.days.clear();
                    return (plan, strength, "NoDays");
                }
                "reps that no exercise can have" => {
                    plan.reps = Some(wrong_reps);
                    return (plan, range(1, 100), "RepsOutsideRange");
                }
                "too many reps for this exercise" => {
                    plan.reps = Some(4);
                    return (plan, range(1, 3), "RepsOutsideRange");
                }
                "too few reps for this exercise" => {
                    plan.reps = Some(7);
                    return (plan, range(8, 20), "RepsOutsideRange");
                }
                "top set on a rest day" => {
                    plan.top_sets.insert(rest_day.unwrap(), top_set);
                    return (plan, strength, "TopSetWithoutDay");
                }
                "endurance on a rest day" => {
                    plan.endurance_days.insert(rest_day.unwrap());
                    return (plan, range(8, 20), "EnduranceWithoutDay");
                }
                "endurance with a short range" => {
                    plan.endurance_days.insert(day);
                    return (plan, range(1, short), "NoEndurance");
                }
                "endurance and a top set" => {
                    plan.endurance_days.insert(day);
                    (range(1, 20), "EnduranceWithTopSet")
                }
                "backoff reps that no exercise can have" => {
                    top_set.backoff_reps = Some(wrong_reps);
                    (range(1, 100), "RepsOutsideRange")
                }
                "top set reps that no exercise can have" => {
                    top_set.reps = Some(wrong_reps);
                    (range(1, 100), "InvalidTopSetReps")
                }
                "wrong number of backoff sets" => {
                    top_set.backoff_sets = Some(wrong_sets);
                    (strength, "InvalidBackoffSets")
                }
                "too big a drop" => {
                    top_set.backoff_drop_percent = Some(wrong_drop);
                    (strength, "InvalidBackoffDrop")
                }
                "chosen dropset reps" => {
                    top_set.reps = Some(volume_reps);
                    top_set.backoff_reps = Some(4);
                    (strength, "DropsetsNotChosen")
                }
                "chosen dropset weight" => {
                    top_set.reps = Some(volume_reps);
                    top_set.backoff_drop_percent = Some(0);
                    (strength, "DropsetsNotChosen")
                }
                "volume top set with a short range" => {
                    top_set.reps = Some(volume_reps);
                    (range(1, 5), "TopSetOutsideRange")
                }
                "auto with a long range" => (range(volume_reps, 20), "NoTopSet"),
                "top set with a very long range" => {
                    top_set.reps = Some(12);
                    (range(long, 100), "NoTopSet")
                }
                _ => unreachable!("{mistake}"),
            };
            plan.top_sets.insert(day, top_set);
            (plan, range, error)
        })
}

proptest! {
    #![proptest_config(config(2000))]

    #[test]
    fn a_mistake_in_an_exercise_is_refused(
        (mut request, mut known) in request(),
        (wrong, rep_range, error) in wrong_exercise(),
        place in any::<Index>(),
    ) {
        let goal = Goal::Bodybuilding;
        known.insert(wrong.name.clone(), KnownExercise { goal, rep_range });
        let place = place.index(request.exercises.len() + 1);
        request.exercises.insert(place, wrong);
        let refused = generate_program(&request, &known).unwrap_err();
        prop_assert_eq!(kind(&refused), error, "{:?}", refused);
    }

    #[test]
    fn a_mistake_in_the_program_is_refused(
        (mut request, known) in request(),
        (change, error) in select(PROGRAM_MISTAKES.to_vec()),
    ) {
        change(&mut request);
        let refused = generate_program(&request, &known).unwrap_err();
        prop_assert_eq!(kind(&refused), error, "{:?}", refused);
    }

    #[test]
    fn mobility_on_a_rest_day_is_refused(
        (mut request, known) in request(),
        mut days in random::some_days(),
        rest_day in select(DAYS.to_vec()),
    ) {
        for plan in &mut request.exercises {
            plan.days.remove(&rest_day);
            plan.top_sets.remove(&rest_day);
            plan.endurance_days.remove(&rest_day);
        }
        request.exercises.retain(|plan| !plan.days.is_empty());
        prop_assume!(!request.exercises.is_empty());
        request.method = Method::PlannedWeeks;
        days.insert(rest_day);
        request.mobility = vec![MobilityPlan { days, ..ankles([]) }];
        let refused = generate_program(&request, &known).unwrap_err();
        prop_assert_eq!(kind(&refused), "MobilityOnRestDay");
    }
}
