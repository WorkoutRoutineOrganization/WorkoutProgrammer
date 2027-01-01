//! Makes random programs that follow every rule about what can be asked for. The tests of
//! both crates use it.
//!
//! The same programs are made every time, so that a pull request can't fail because of
//! chance. Set `PROPTEST_RNG_SEED` to any number to try others, and `PROPTEST_CASES` to
//! choose how many.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::{Index, select, subsequence};
use proptest::test_runner::RngSeed;
use workout_core::{
    Day, ExercisePlan, Intensity, KnownExercise, Method, MobilityPlan, Position, ProgramRequest,
    Step, TopSetChoice, Volume, WeekSettings,
};

pub const DAYS: [Day; 7] = [
    Day::Monday,
    Day::Tuesday,
    Day::Wednesday,
    Day::Thursday,
    Day::Friday,
    Day::Saturday,
    Day::Sunday,
];

/// An exercise that can be planned, and what the exercise list says about it, if it is
/// there.
#[derive(Debug, Clone)]
pub struct Lift {
    pub name: String,
    pub known: Option<KnownExercise>,
}

pub fn config(cases: u32) -> ProptestConfig {
    let from_environment = ProptestConfig::default();
    ProptestConfig {
        cases: match std::env::var_os("PROPTEST_CASES") {
            Some(_) => from_environment.cases,
            None => cases,
        },
        rng_seed: match from_environment.rng_seed {
            RngSeed::Random => RngSeed::Fixed(1),
            chosen => chosen,
        },
        // The seed is enough to get the same failure again.
        failure_persistence: None,
        // Looking for the smallest program that fails could take minutes.
        max_shrink_time: 3000,
        ..from_environment
    }
}

pub fn week() -> impl Strategy<Value = WeekSettings> {
    let volumes = vec![Volume::Low, Volume::Medium, Volume::High];
    (select(Intensity::ALL.to_vec()), select(volumes))
        .prop_map(|(intensity, volume)| WeekSettings { intensity, volume })
}

/// A program with these lifts that follows either method. Only a chosen drop to the
/// backoff sets can still be too small.
pub fn request(
    lifts: Vec<Lift>,
    weeks: impl Strategy<Value = Vec<WeekSettings>>,
) -> impl Strategy<Value = ProgramRequest> {
    let exercises: Vec<_> = lifts.iter().map(exercise).collect();
    (weeks, exercises, mobility(), any::<bool>()).prop_map(
        |(mut weeks, exercises, mut mobility, is_emerging)| {
            let training_days: BTreeSet<Day> = exercises
                .iter()
                .flat_map(|exercise| exercise.days.iter().copied())
                .collect();
            for plan in &mut mobility {
                plan.days.retain(|day| training_days.contains(day));
            }
            mobility.retain(|plan| !plan.days.is_empty());

            let has_top_set = exercises.iter().any(|plan| !plan.top_sets.is_empty());
            let method = if is_emerging && has_top_set && week_has_top_sets(weeks[0]) {
                weeks.truncate(1);
                Method::EmergingStrategies
            } else {
                Method::PlannedWeeks
            };
            ProgramRequest {
                method,
                weeks,
                exercises,
                mobility,
            }
        },
    )
}

/// Light and Max weeks have none, whatever is chosen.
pub fn week_has_top_sets(week: WeekSettings) -> bool {
    !matches!(
        week.intensity,
        Intensity::Max | Intensity::LightPlus | Intensity::Light
    )
}

pub fn some_days() -> impl Strategy<Value = BTreeSet<Day>> {
    subsequence(DAYS.to_vec(), 1..=7).prop_map(BTreeSet::from_iter)
}

fn mobility() -> impl Strategy<Value = Vec<MobilityPlan>> {
    let positions = subsequence(Position::ALL.to_vec(), 0..=6).prop_shuffle();
    positions.prop_flat_map(|positions| {
        let plan = |position| {
            (select(Step::ALL.to_vec()), some_days()).prop_map(move |(step, days)| MobilityPlan {
                position,
                step,
                days,
            })
        };
        positions.into_iter().map(plan).collect::<Vec<_>>()
    })
}

/// What an exercise does on one of its days.
#[derive(Debug, Clone)]
enum DayPlan {
    Usual,
    TopSet(TopSetChoice),
    Endurance,
}

fn exercise(lift: &Lift) -> impl Strategy<Value = ExercisePlan> + use<> {
    let name = lift.name.clone();
    (
        // Spaces around a name don't matter.
        select(vec!["", " "]),
        some_days(),
        optional_reps(lift, 1..=12),
        vec(day_plan(lift), 7),
    )
        .prop_map(move |(space, days, reps, day_plans)| {
            let mut plan = ExercisePlan {
                name: format!("{space}{name}{space}"),
                days,
                reps,
                top_sets: Default::default(),
                endurance_days: Default::default(),
            };
            for (&day, day_plan) in plan.days.iter().zip(day_plans) {
                match day_plan {
                    DayPlan::Usual => {}
                    DayPlan::TopSet(choice) => {
                        plan.top_sets.insert(day, choice);
                    }
                    DayPlan::Endurance => {
                        plan.endurance_days.insert(day);
                    }
                }
            }
            plan
        })
}

/// The reps that an exercise is suggested for, of those in `wanted`.
fn suggested_reps(lift: &Lift, wanted: RangeInclusive<u8>) -> Vec<u8> {
    let suits = |reps: &u8| {
        lift.known
            .is_none_or(|known| known.rep_range.contains(*reps))
    };
    wanted.filter(suits).collect()
}

fn optional_reps(lift: &Lift, wanted: RangeInclusive<u8>) -> BoxedStrategy<Option<u8>> {
    match suggested_reps(lift, wanted) {
        none if none.is_empty() => Just(None).boxed(),
        reps => option::of(select(reps)).boxed(),
    }
}

fn day_plan(lift: &Lift) -> impl Strategy<Value = DayPlan> + use<> {
    let mut choices = vec![Just(DayPlan::Usual).boxed()];
    // Auto needs an exercise that can have five reps or fewer.
    if !suggested_reps(lift, 1..=5).is_empty() {
        let choice = (
            optional_reps(lift, 1..=5),
            option::of(1..=10_u8),
            optional_reps(lift, 1..=12),
            option::of(0..=50_u8),
        );
        let heavy = choice.prop_map(|(reps, backoff_sets, backoff_reps, drop)| {
            DayPlan::TopSet(TopSetChoice {
                reps,
                backoff_sets,
                backoff_reps,
                backoff_drop_percent: drop,
            })
        });
        choices.push(heavy.boxed());
    }
    let volume_reps = suggested_reps(lift, 6..=12);
    if !volume_reps.is_empty() {
        let choice = (select(volume_reps), option::of(1..=10_u8));
        let volume = choice.prop_map(|(reps, backoff_sets)| {
            DayPlan::TopSet(TopSetChoice {
                reps: Some(reps),
                backoff_sets,
                ..TopSetChoice::default()
            })
        });
        choices.push(volume.boxed());
    }
    if !suggested_reps(lift, 15..=100).is_empty() {
        choices.push(Just(DayPlan::Endurance).boxed());
    }
    any::<Index>().prop_flat_map(move |index| index.get(&choices).clone())
}
