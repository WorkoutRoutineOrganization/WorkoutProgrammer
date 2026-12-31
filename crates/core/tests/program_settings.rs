//! Checks that a generated program is what its settings ask for: the volume and intensity
//! of each week, the days and order of the exercises, and the top set of each day.
//!
//! The expected numbers are typed in from the README and are not taken from the code under
//! test. Most tests go through every combination of the settings that they are about.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use workout_core::{
    Day, ExercisePlan, Goal, Intensity, KnownExercise, Method, PlannedExercise, Prescription,
    Program, ProgramRequest, RepRange, RequestError, TopSetChoice, Volume, Week, WeekSettings,
    generate_easier_week, generate_program,
};

const VOLUMES: [Volume; 3] = [Volume::Low, Volume::Medium, Volume::High];

const DAYS: [Day; 7] = [
    Day::Monday,
    Day::Tuesday,
    Day::Wednesday,
    Day::Thursday,
    Day::Friday,
    Day::Saturday,
    Day::Sunday,
];

/// The exercises that [`known_exercises`] knows, one for each goal.
const LIFTS: [(&str, Goal); 4] = [
    ("Snatch", Goal::Competition),
    ("Snatch pull", Goal::MaxPower),
    ("Back squat", Goal::GeneralStrength),
    ("Curl", Goal::Bodybuilding),
];

fn known_exercises() -> HashMap<String, KnownExercise> {
    LIFTS
        .into_iter()
        .map(|(name, goal)| {
            let rep_range = goal.rep_range();
            (name.to_owned(), KnownExercise { goal, rep_range })
        })
        .collect()
}

/// Every intensity from heaviest to lightest, each with low, medium and high volume.
fn all_weeks() -> Vec<WeekSettings> {
    Intensity::ALL
        .into_iter()
        .flat_map(|intensity| VOLUMES.map(|volume| WeekSettings { intensity, volume }))
        .collect()
}

fn has_top_sets(week: WeekSettings) -> bool {
    match week.intensity {
        Intensity::HeavyPlus | Intensity::Heavy => true,
        Intensity::ModeratePlus | Intensity::Moderate => true,
        Intensity::Max | Intensity::LightPlus | Intensity::Light => false,
    }
}

fn plan(name: &str, days: &[Day]) -> ExercisePlan {
    ExercisePlan {
        name: name.to_owned(),
        days: days.iter().copied().collect(),
        reps: None,
        top_sets: BTreeMap::new(),
        endurance_days: BTreeSet::new(),
    }
}

fn request(weeks: Vec<WeekSettings>, exercises: Vec<ExercisePlan>) -> ProgramRequest {
    ProgramRequest {
        method: Method::PlannedWeeks,
        weeks,
        exercises,
        mobility: Vec::new(),
    }
}

fn generate(weeks: Vec<WeekSettings>, exercises: Vec<ExercisePlan>) -> Program {
    generate_program(&request(weeks, exercises), &known_exercises()).unwrap()
}

/// The work for one exercise on each of its days.
fn work(week: &Week, name: &str) -> BTreeMap<Day, Prescription> {
    let of_day = |exercises: &[PlannedExercise]| {
        let found = exercises.iter().find(|exercise| exercise.name == name);
        found.map(|exercise| exercise.prescription)
    };
    week.workouts
        .iter()
        .filter_map(|workout| Some((workout.day, of_day(&workout.exercises)?)))
        .collect()
}

/// Sets such as `5 x 3 at 84%`, or `4 x 8-12` if the reps aren't exact.
fn describe(work: &Prescription) -> String {
    match (work.reps, work.percent_of_one_rep_max, work.flexible_reps) {
        (Some(reps), Some(percent), None) => format!("{} x {reps} at {percent}%", work.sets),
        (None, None, Some(range)) => format!("{} x {}-{}", work.sets, range.min(), range.max()),
        _ => format!("Contradictory: {work:?}"),
    }
}

/// Checks the work for one exercise in [`all_weeks`], with one row for each intensity.
fn assert_schemes(name: &str, expected: [[&str; 3]; 7]) {
    let program = generate(all_weeks(), vec![plan(name, &[Day::Monday])]);
    let expected = expected.into_iter().flatten();
    assert_eq!(program.weeks.len(), 21);
    for (week, expected) in program.weeks.iter().zip(expected) {
        let work = work(week, name)[&Day::Monday];
        assert_eq!(describe(&work), expected, "{name} in {:?}", week.settings);
        assert_eq!(work.top_set, None);
    }
}

const FROM_THE_WEEK_ALONE: [[&str; 3]; 7] = [
    ["4 x 1 at 98%", "7 x 1 at 98%", "10 x 1 at 98%"],
    ["4 x 1 at 94%", "4 x 2 at 91%", "5 x 2 at 91%"],
    ["5 x 2 at 86%", "5 x 3 at 84%", "5 x 4 at 81%"],
    ["4 x 3 at 74%", "6 x 3 at 74%", "6 x 4 at 72%"],
    ["4 x 3 at 70%", "6 x 3 at 70%", "6 x 4 at 68%"],
    ["6 x 3 at 68%", "6 x 4 at 66%", "6 x 5 at 64%"],
    ["6 x 3 at 65%", "6 x 4 at 63%", "6 x 5 at 61%"],
];

#[test]
fn unlisted_and_max_power_exercises_follow_the_week_alone() {
    assert_schemes("Something new", FROM_THE_WEEK_ALONE);
    assert_schemes("Snatch pull", FROM_THE_WEEK_ALONE);
}

/// They have at most three reps, and 4, 5 or 6 sets in weeks that aren't heavy.
#[test]
fn competition_lifts_get_few_sets_in_weeks_that_are_not_heavy() {
    let [max, heavy_plus, [heavy_low, heavy_medium, _], ..] = FROM_THE_WEEK_ALONE;
    assert_schemes(
        "Snatch",
        [
            max,
            heavy_plus,
            [heavy_low, heavy_medium, "6 x 3 at 84%"],
            ["4 x 3 at 74%", "5 x 3 at 74%", "6 x 3 at 74%"],
            ["4 x 3 at 70%", "5 x 3 at 70%", "6 x 3 at 70%"],
            ["4 x 3 at 68%", "5 x 3 at 68%", "6 x 3 at 68%"],
            ["4 x 3 at 65%", "5 x 3 at 65%", "6 x 3 at 65%"],
        ],
    );
}

#[test]
fn squats_build_muscle_in_high_volume_weeks_that_are_not_heavy() {
    let mut expected = FROM_THE_WEEK_ALONE;
    for row in &mut expected[3..] {
        row[2] = "4 x 8-12";
    }
    assert_schemes("Back squat", expected);
}

#[test]
fn only_volume_changes_bodybuilding_exercises() {
    assert_schemes("Curl", [["2 x 8-20", "3 x 8-20", "4 x 8-20"]; 7]);
}

/// Goes through every pair of day choices for two exercises.
#[test]
fn every_exercise_is_done_on_its_days_and_no_others() {
    let choices: Vec<Vec<Day>> = (1..1 << DAYS.len())
        .map(|chosen| {
            let is_chosen = |&(index, _): &(usize, Day)| chosen & (1 << index) != 0;
            let days = DAYS.into_iter().enumerate().filter(is_chosen);
            days.map(|(_, day)| day).collect()
        })
        .collect();
    assert_eq!(choices.len(), 127);
    let known = known_exercises();
    let week = WeekSettings {
        intensity: Intensity::Moderate,
        volume: Volume::Medium,
    };
    for first in &choices {
        for second in &choices {
            // Not in the order of the alphabet, or of the list.
            let exercises = vec![plan("Snatch", first), plan("Back squat", second)];
            let program = generate_program(&request(vec![week], exercises), &known).unwrap();
            let actual: Vec<(Day, Vec<&str>)> = program.weeks[0]
                .workouts
                .iter()
                .map(|workout| {
                    let names = workout.exercises.iter().map(|e| e.name.as_str());
                    (workout.day, names.collect())
                })
                .collect();
            let expected: Vec<(Day, Vec<&str>)> = DAYS
                .into_iter()
                .filter_map(|day| {
                    let mut names = Vec::new();
                    if first.contains(&day) {
                        names.push("Snatch");
                    }
                    if second.contains(&day) {
                        names.push("Back squat");
                    }
                    (!names.is_empty()).then_some((day, names))
                })
                .collect();
            assert_eq!(actual, expected);
        }
    }
}

/// A squat with different work on each of its days, and simpler exercises around it.
fn mixed_exercises() -> Vec<ExercisePlan> {
    let mut squat = plan("Back squat", &[Day::Monday, Day::Wednesday, Day::Friday]);
    squat.reps = Some(6);
    squat.top_sets = BTreeMap::from([
        (Day::Monday, top_set(Some(8))),
        (Day::Wednesday, top_set(None)),
    ]);
    vec![
        plan("Snatch", &[Day::Monday, Day::Friday]),
        squat,
        plan("Curl", &[Day::Friday, Day::Sunday]),
    ]
}

#[test]
fn a_week_depends_only_on_its_own_settings() {
    // More than twice through every week, up to the most weeks a program can have.
    let weeks: Vec<_> = all_weeks().into_iter().cycle().take(52).collect();
    let program = generate(weeks.clone(), mixed_exercises());
    assert_eq!(program.weeks.len(), 52);
    for (week, settings) in program.weeks.iter().zip(weeks) {
        assert_eq!(week.settings, settings);
        let alone = generate(vec![settings], mixed_exercises());
        assert_eq!(*week, alone.weeks[0]);
    }
}

#[test]
fn an_exercise_does_not_depend_on_the_others() {
    let together = generate(all_weeks(), mixed_exercises());
    for exercise in mixed_exercises() {
        let name = exercise.name.clone();
        let alone = generate(all_weeks(), vec![exercise]);
        for (together, alone) in together.weeks.iter().zip(&alone.weeks) {
            assert_eq!(work(together, &name), work(alone, &name));
        }
    }
}

fn top_set(reps: Option<u8>) -> TopSetChoice {
    TopSetChoice {
        reps,
        ..TopSetChoice::default()
    }
}

/// The work for a lift with this top set on Monday and none on Thursday, in every week
/// that has top sets.
fn with_top_set(name: &str, choice: TopSetChoice) -> Vec<(WeekSettings, Prescription)> {
    let mut exercise = plan(name, &[Day::Monday, Day::Thursday]);
    exercise.top_sets.insert(Day::Monday, choice);
    let program = generate(all_weeks(), vec![exercise]);
    let without = generate(all_weeks(), vec![plan(name, &[Day::Thursday])]);

    let mut found = Vec::new();
    for (week, without) in program.weeks.iter().zip(&without.weeks) {
        let (days, usual) = (work(week, name), work(without, name)[&Day::Thursday]);
        let context = format!("{name} with {choice:?} in {:?}", week.settings);
        assert_eq!(days[&Day::Thursday], usual, "{context}");
        if has_top_sets(week.settings) {
            assert!(days[&Day::Monday].top_set.is_some(), "{context}");
            found.push((week.settings, days[&Day::Monday]));
        } else {
            assert_eq!(days[&Day::Monday], usual, "{context}");
        }
    }
    assert_eq!(found.len(), 12);
    found
}

#[test]
fn a_heavy_top_set_comes_before_lighter_backoff_sets() {
    for (name, most_reps) in [("Snatch", 3), ("Snatch pull", 5), ("Back squat", 5)] {
        for reps in 1..=most_reps {
            for (week, work) in with_top_set(name, top_set(Some(reps))) {
                let context = format!("{name} in {week:?}: {work:?}");
                let top = work.top_set.unwrap();
                assert_eq!((top.reps, top.rpe), (reps, 8), "{context}");
                assert!(top.backoff_drop_percent.unwrap() >= 5, "{context}");
                assert!(work.sets >= 1, "{context}");
                if let Some(percent) = work.percent_of_one_rep_max {
                    assert!(percent < top.percent_of_one_rep_max, "{context}");
                }
            }
        }
    }
}

#[test]
fn auto_chooses_the_top_set_from_the_week() {
    for (week, work) in with_top_set("Back squat", top_set(None)) {
        let expected = match (week.intensity, week.volume) {
            (Intensity::HeavyPlus | Intensity::Heavy, _) => (1, 93),
            (_, Volume::High) => (5, 84),
            _ => (3, 88),
        };
        let top = work.top_set.unwrap();
        assert_eq!((top.reps, top.percent_of_one_rep_max), expected, "{week:?}");
    }
}

/// Heavy+ weeks are left out, because they are an exception to this rule.
#[test]
fn longer_top_sets_leave_fewer_backoff_sets() {
    let by_reps = [1, 2, 3, 4, 5].map(|reps| with_top_set("Something new", top_set(Some(reps))));
    for index in 0..by_reps[0].len() {
        let week = by_reps[0][index].0;
        if week.intensity == Intensity::HeavyPlus {
            continue;
        }
        let sets = by_reps.each_ref().map(|weeks| weeks[index].1.sets);
        assert!(sets.is_sorted_by(|a, b| a >= b), "{week:?}: {sets:?}");
        assert!(sets[0] > sets[4], "{week:?}: {sets:?}");
    }
}

#[test]
fn dropsets_keep_the_weight_of_a_volume_top_set() {
    for (name, least_reps) in [("Back squat", 6), ("Curl", 8), ("Something new", 6)] {
        for reps in least_reps..=12 {
            for (week, work) in with_top_set(name, top_set(Some(reps))) {
                let context = format!("{name} in {week:?}: {work:?}");
                let top = work.top_set.unwrap();
                assert_eq!((top.reps, top.rpe), (reps, 9), "{context}");
                assert_eq!(top.backoff_drop_percent, Some(0), "{context}");
                let percent = Some(top.percent_of_one_rep_max);
                assert_eq!(work.percent_of_one_rep_max, percent, "{context}");
                let sets = match week.volume {
                    Volume::Low => 4,
                    Volume::Medium => 5,
                    Volume::High => 6,
                };
                assert_eq!(work.sets, sets, "{context}");
                // From half to two thirds of the reps in the top set.
                let dropset = work.reps.unwrap();
                assert!(dropset * 2 >= reps && dropset * 3 <= reps * 2, "{context}");
            }
        }
    }
}

#[test]
fn chosen_backoff_sets_are_used_as_they_are() {
    for sets in 1..=10 {
        for reps in [None, Some(3), Some(8)] {
            let choice = TopSetChoice {
                backoff_sets: Some(sets),
                ..top_set(reps)
            };
            for (week, work) in with_top_set("Back squat", choice) {
                assert_eq!(work.sets, sets, "{choice:?} in {week:?}");
            }
        }
    }
    for reps in 1..=12 {
        let choice = TopSetChoice {
            backoff_reps: Some(reps),
            backoff_drop_percent: Some(40),
            ..top_set(Some(1))
        };
        for (week, work) in with_top_set("Back squat", choice) {
            let context = format!("{choice:?} in {week:?}: {work:?}");
            assert_eq!((work.reps, work.flexible_reps), (Some(reps), None));
            let top = work.top_set.unwrap();
            assert_eq!(top.backoff_drop_percent, Some(40), "{context}");
            // 40% off the 93% of a single.
            assert_eq!(work.percent_of_one_rep_max, Some(56), "{context}");
        }
    }
}

#[test]
fn chosen_reps_are_used_in_every_week_but_max() {
    for reps in 1..=12 {
        let mut exercise = plan("Back squat", &[Day::Monday]);
        exercise.reps = Some(reps);
        for week in generate(all_weeks(), vec![exercise]).weeks {
            let expected = match week.settings.intensity {
                Intensity::Max => 1,
                _ => reps,
            };
            let work = work(&week, "Back squat")[&Day::Monday];
            assert_eq!(work.reps, Some(expected), "{:?}", week.settings);
        }
    }
}

/// Going past 12 reps would leave the part of the curves that makes sense.
#[test]
fn strength_work_never_has_more_than_twelve_reps() {
    for (name, goal) in LIFTS {
        if goal == Goal::Bodybuilding {
            continue;
        }
        for week in generate(all_weeks(), vec![plan(name, &[Day::Monday])]).weeks {
            let work = work(&week, name)[&Day::Monday];
            let reps = work.reps.or(work.flexible_reps.map(RepRange::max));
            assert!(reps.unwrap() <= 12, "{name} in {:?}", week.settings);
        }
    }
}

#[test]
fn an_easier_week_keeps_the_structure_of_any_week() {
    let known = known_exercises();
    for settings in all_weeks() {
        let request = request(vec![settings], mixed_exercises());
        let hard = &generate_program(&request, &known).unwrap().weeks[0];
        let easier = generate_easier_week(&request, &known).unwrap();

        assert_eq!(easier.settings.intensity, Intensity::Light);
        let days = |week: &Week| week.workouts.iter().map(|w| w.day).collect::<Vec<_>>();
        assert_eq!(days(&easier), days(hard));
        for name in ["Snatch", "Back squat", "Curl"] {
            let (hard, easier) = (work(hard, name), work(&easier, name));
            assert!(hard.keys().eq(easier.keys()));
            for (hard, easier) in hard.values().zip(easier.values()) {
                let hard_sets = hard.sets + u8::from(hard.top_set.is_some());
                assert_eq!(easier.top_set, None);
                assert!((1..=hard_sets.div_ceil(2)).contains(&easier.sets));
            }
        }
    }
}

/// The database and the logs treat all of these names as the same exercise.
#[test]
fn the_same_exercise_cannot_be_listed_twice() {
    for name in ["Back squat", "BACK SQUAT", " Back squat ", "Back  squat"] {
        let exercises = vec![
            plan("Back squat", &[Day::Monday]),
            plan(name, &[Day::Monday]),
        ];
        let refused = generate_program(&request(all_weeks(), exercises), &known_exercises());
        assert!(
            matches!(refused, Err(RequestError::DuplicateExercise { .. })),
            "{name:?} was planned besides Back squat"
        );
    }
}
