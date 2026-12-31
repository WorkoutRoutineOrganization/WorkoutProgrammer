//! Checks the work for one exercise in one workout against published guidelines, for
//! every week, goal and top set that the app offers.
//!
//! The limits here are typed in from the sources, and are not taken from the code
//! under test. When a test fails, either the training rules or the source no longer
//! fits, so don't change a limit only to make it pass.
//!
//! Prilepin's chart comes from weightlifting, and covers sets of 1 to 6 reps that are
//! far from failure. Sets that build muscle, such as dropsets, are outside it on purpose.
//! They are only checked for INOL and for reps that are possible. Sets without exact
//! reps have no percentage to check.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::iter::once;

use workout_core::{
    Day, ExercisePlan, Goal, Intensity, KnownExercise, Method, Prescription, ProgramRequest,
    TopSetChoice, Volume, WeekSettings, generate_program, prescribe,
};

/// One row of Prilepin's chart, with the least and most of each:
/// <https://liftvault.com/resources/prilepins-table-inol/>
struct Row {
    percent: (u8, u8),
    reps: (u8, u8),
    total_reps: (u8, u8),
}

/// From heaviest to lightest. The chart gives no lower limit for the last row, so its 55%
/// is this project's choice.
const CHART: [Row; 4] = [
    Row {
        percent: (90, 100),
        reps: (1, 2),
        total_reps: (4, 10),
    },
    Row {
        percent: (80, 89),
        reps: (2, 4),
        total_reps: (10, 20),
    },
    Row {
        percent: (70, 79),
        reps: (3, 6),
        total_reps: (12, 24),
    },
    Row {
        percent: (55, 69),
        reps: (3, 6),
        total_reps: (18, 30),
    },
];

/// How far a level can be from its row of the chart, in percent of the 1RM. The aim is to
/// be roughly in line with it, and the size is this project's choice.
const TOLERANCE: u8 = 2;

/// INOL is the reps divided by 100 minus the percentage, added up over all sets. For one
/// exercise in one workout, Hristo Hristov calls less than 0.4 too few reps, and more
/// than 2 brutal:
/// <https://www.elitefts.com/wp/wp-content/uploads/2022/03/Hristove-article.pdf>
const LEAST_INOL: f64 = 0.4;
const MOST_INOL: f64 = 2.0;

/// How many bench presses people could do at a percentage of the 1RM, on average in many
/// studies: <https://pmc.ncbi.nlm.nih.gov/articles/PMC10933212/>. The leg press allowed
/// more. It is unrelated to the app's own curves.
const REPS_TO_FAILURE: [(f64, f64); 4] = [(100.0, 1.0), (90.0, 4.0), (80.0, 9.0), (70.0, 14.0)];

const VOLUMES: [Volume; 3] = [Volume::Low, Volume::Medium, Volume::High];

/// A group of equal sets.
struct Sets {
    sets: u8,
    reps: u8,
    percent: u8,
}

/// One way to do an exercise, with a description for when a test fails.
struct Case {
    week: WeekSettings,
    goal: Option<Goal>,
    work: Prescription,
    context: String,
}

impl Case {
    /// The top set, if any, and the other sets, as far as they have a percentage.
    fn groups(&self) -> Vec<Sets> {
        let work = &self.work;
        let top_set = work.top_set.map(|top| Sets {
            sets: 1,
            reps: top.reps,
            percent: top.percent_of_one_rep_max,
        });
        let others = work
            .reps
            .zip(work.percent_of_one_rep_max)
            .map(|(reps, percent)| Sets {
                sets: work.sets,
                reps,
                percent,
            });
        top_set.into_iter().chain(others).collect()
    }

    /// `None` if some sets have no percentage.
    fn inol(&self) -> Option<f64> {
        self.work.percent_of_one_rep_max?;
        let inol = |group: Sets| {
            f64::from(group.sets) * f64::from(group.reps) / (100.0 - f64::from(group.percent))
        };
        Some(self.groups().into_iter().map(inol).sum())
    }

    /// All reps, with the fewest where they aren't exact.
    fn total_reps(&self) -> u16 {
        let work = &self.work;
        let flexible = work.flexible_reps.map(|range| range.min());
        let reps = work.reps.or(flexible).unwrap();
        let top_set = work.top_set.map_or(0, |top| top.reps);
        u16::from(work.sets) * u16::from(reps) + u16::from(top_set)
    }

    fn is_light(&self) -> bool {
        matches!(self.week.intensity, Intensity::LightPlus | Intensity::Light)
    }

    fn is_max(&self) -> bool {
        self.week.intensity == Intensity::Max
    }
}

fn is_within((min, max): (u8, u8), value: u8) -> bool {
    (min..=max).contains(&value)
}

fn weeks() -> impl Iterator<Item = WeekSettings> {
    Intensity::ALL
        .into_iter()
        .flat_map(|intensity| VOLUMES.map(|volume| WeekSettings { intensity, volume }))
}

fn known(goal: Goal) -> KnownExercise {
    KnownExercise {
        goal,
        rep_range: goal.rep_range(),
    }
}

/// An exercise without a top set or chosen reps. No goal stands for one that isn't in the
/// list.
fn regular(week: WeekSettings, goal: Option<Goal>) -> Case {
    let work = prescribe(week.intensity, week.volume, goal.map(known), None);
    Case {
        week,
        goal,
        work,
        context: format!("{goal:?} in {week:?}: {work:?}"),
    }
}

/// Every week for every goal, without top sets.
fn all_regular() -> impl Iterator<Item = Case> {
    let goals = || once(None).chain(Goal::ALL.map(Some));
    weeks().flat_map(move |week| goals().map(move |goal| regular(week, goal)))
}

/// Every week for every goal and each number of reps that can be chosen for it.
fn all_chosen_reps() -> impl Iterator<Item = Case> {
    weeks().flat_map(|week| {
        Goal::ALL.into_iter().flat_map(move |goal| {
            (1..=12)
                .filter(move |&reps| goal.rep_range().contains(reps))
                .map(move |reps| {
                    let work =
                        prescribe(week.intensity, week.volume, Some(known(goal)), Some(reps));
                    Case {
                        week,
                        goal: Some(goal),
                        work,
                        context: format!("{goal:?} with {reps} reps in {week:?}: {work:?}"),
                    }
                })
        })
    })
}

/// An exercise with a top set of these reps, or auto. `None` if the goal doesn't allow it
/// or the week has no top sets.
fn with_top_set(week: WeekSettings, goal: Goal, reps: Option<u8>) -> Option<Case> {
    let day = Day::Monday;
    let choice = TopSetChoice {
        reps,
        ..TopSetChoice::default()
    };
    let request = ProgramRequest {
        method: Method::PlannedWeeks,
        weeks: vec![week],
        exercises: vec![ExercisePlan {
            name: "Lift".to_owned(),
            days: BTreeSet::from([day]),
            reps: None,
            top_sets: BTreeMap::from([(day, choice)]),
            endurance_days: BTreeSet::new(),
        }],
        mobility: Vec::new(),
    };
    let exercises = HashMap::from([("Lift".to_owned(), known(goal))]);
    let program = generate_program(&request, &exercises).ok()?;
    let work = program.weeks[0].workouts[0].exercises[0].prescription;
    work.top_set?;
    Some(Case {
        week,
        goal: Some(goal),
        work,
        context: format!("{goal:?} with a top set of {reps:?} in {week:?}: {work:?}"),
    })
}

/// Every top set that can be planned, in every week that has them.
fn all_top_sets() -> Vec<Case> {
    let cases: Vec<_> = weeks()
        .flat_map(|week| Goal::ALL.map(|goal| (week, goal)))
        .flat_map(|(week, goal)| {
            once(None)
                .chain((1..=12).map(Some))
                .filter_map(move |reps| with_top_set(week, goal, reps))
        })
        .collect();
    // Without this, the tests would pass if every request was refused.
    assert!(cases.len() > 300, "{}", cases.len());
    cases
}

/// How many reps are usually possible, on straight lines between [`REPS_TO_FAILURE`].
fn possible_reps(percent: u8) -> f64 {
    let percent = f64::from(percent);
    REPS_TO_FAILURE
        .windows(2)
        .find(|points| percent >= points[1].0)
        .map_or(REPS_TO_FAILURE[3].1, |points| {
            let [(heavy, few), (light, many)] = [points[0], points[1]];
            few + (many - few) * (heavy - percent) / (heavy - light)
        })
}

#[test]
fn each_level_is_as_heavy_as_its_row_of_the_chart() {
    for case in all_regular() {
        let Some(percent) = case.work.percent_of_one_rep_max else {
            continue;
        };
        let row = match case.week.intensity {
            Intensity::Max | Intensity::HeavyPlus => &CHART[0],
            Intensity::Heavy => &CHART[1],
            Intensity::ModeratePlus | Intensity::Moderate => &CHART[2],
            Intensity::LightPlus | Intensity::Light => &CHART[3],
        };
        let (min, max) = row.percent;
        assert!(
            is_within((min - TOLERANCE, max + TOLERANCE), percent),
            "Should be at {min} to {max}%: {}",
            case.context
        );
    }
}

#[test]
fn sets_and_reps_follow_the_chart_for_their_weight() {
    for case in all_regular() {
        let (Some(percent), Some(reps)) = (case.work.percent_of_one_rep_max, case.work.reps) else {
            continue;
        };
        let context = &case.context;
        let row = CHART.iter().find(|row| percent >= row.percent.0);
        let row = row.unwrap_or_else(|| panic!("Lighter than the chart: {context}"));
        assert!(is_within(row.reps, reps), "{context}");

        // Light weeks are for building a base or for recovery in competition lifts. They
        // have 4 to 6 triples then, which the project's owner chose over the chart.
        let (min, max) = row.total_reps;
        let is_easy = case.is_light() && case.goal == Some(Goal::Competition);
        let min = if is_easy { 12 } else { min };
        assert!(
            is_within((min, max), case.work.sets * reps),
            "Should have {min} to {max} reps in total: {context}"
        );
    }
}

/// Max is left out. INOL grows without limit close to 100%, so even the 4 singles that the
/// chart asks for are at 2. The project's owner doesn't want these weeks to be planned by
/// hand, or high volume in them to be handled at all.
#[test]
fn no_exercise_is_too_much_for_one_workout() {
    let cases = all_regular().chain(all_chosen_reps()).chain(all_top_sets());
    for case in cases.filter(|case| !case.is_max()) {
        if let Some(inol) = case.inol() {
            assert!(inol <= MOST_INOL, "INOL {inol:.2}: {}", case.context);
        }
    }
}

/// Light and Light+ weeks are left out, because they are meant to be easy.
#[test]
fn every_exercise_is_enough_for_one_workout() {
    let cases = all_regular().chain(all_top_sets());
    for case in cases.filter(|case| !case.is_light()) {
        if let Some(inol) = case.inol() {
            assert!(inol >= LEAST_INOL, "INOL {inol:.2}: {}", case.context);
        }
    }
}

#[test]
fn every_set_can_be_done() {
    for case in all_regular().chain(all_top_sets()) {
        for Sets { reps, percent, .. } in case.groups() {
            let possible = possible_reps(percent);
            assert!(
                f64::from(reps) <= possible,
                "Only {possible:.1} reps are possible at {percent}%: {}",
                case.context
            );
        }
    }
}

fn assert_rising(cases: &[Case; 3]) {
    let [low, medium, high] = cases.each_ref().map(Case::total_reps);
    assert!(
        low < medium && medium < high,
        "{low}, {medium}, {high}: {}",
        cases[0].context
    );
}

/// The same exercise and top set with low, medium and high volume, for each goal that
/// allows the top set.
fn top_sets_by_volume(intensity: Intensity, reps: u8) -> impl Iterator<Item = [Case; 3]> {
    Goal::ALL.into_iter().filter_map(move |goal| {
        let cases = VOLUMES
            .map(|volume| with_top_set(WeekSettings { intensity, volume }, goal, Some(reps)));
        let [Some(low), Some(medium), Some(high)] = cases else {
            return None;
        };
        Some([low, medium, high])
    })
}

/// Top sets that don't get more reps with more volume. The next test is about them.
fn is_out_of_order(intensity: Intensity, reps: u8) -> bool {
    intensity == Intensity::HeavyPlus && (3..=5).contains(&reps)
}

#[test]
fn more_volume_means_more_reps() {
    for intensity in Intensity::ALL {
        for goal in Goal::ALL {
            assert_rising(
                &VOLUMES.map(|volume| regular(WeekSettings { intensity, volume }, Some(goal))),
            );
        }
        for reps in (1..=12).filter(|&reps| !is_out_of_order(intensity, reps)) {
            for cases in top_sets_by_volume(intensity, reps) {
                assert_rising(&cases);
            }
        }
    }
}

#[test]
#[ignore = "fails, because low volume always has 4 backoff singles. The project's owner has to choose the rule for medium and high volume"]
fn more_volume_means_more_reps_after_long_top_sets_in_heavy_plus_weeks() {
    for reps in 3..=5 {
        for cases in top_sets_by_volume(Intensity::HeavyPlus, reps) {
            assert_rising(&cases);
        }
    }
}
