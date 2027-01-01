//! Made-up lifters train through whole programs, log what they did, and ask the app what
//! to do next. Because their real strength is known here, the advice can be checked
//! against it, which logs of real people don't allow.
//!
//! This tests the logic of the advice and not whether the training works. How the lifters
//! get stronger is an assumption, so nothing here says what real people will gain.
//!
//! The numbers are random but the same on every run. To see the shares behind the limits:
//! `cargo test -p workout-api --test simulated_lifters -- --nocapture`

use std::f64::consts::TAU;

use serde::Deserialize;
use serde_json::{Value, json};
use workout_api::{
    Database, NewOneRepMax, NewProgram, NewRegularSetLog, NewTopSetLog, NewWeek, NextWeek,
    OffTarget, Suggestion, WorkDone,
};
use workout_core::{Day, ProgramRequest, generate_program};

/// Enough that a share is off by chance by at most about 5 percentage points. More make it
/// more exact and slower.
const LIFTERS: u64 = 100;

const START_KG: f64 = 180.0;
const SQUAT: &str = "Back squat";

// ---------------------------------------------------------------------------
// The lifters
// ---------------------------------------------------------------------------

/// How a lifter's real 1RM changes while the same week is repeated.
#[derive(Clone, Copy)]
struct Trend {
    /// In percent of the starting 1RM for each week, up to the peak.
    gain: f64,
    /// The last week that makes the lifter stronger.
    peak: usize,
    /// In percent for each week after the peak.
    loss: f64,
}

impl Trend {
    const fn rising(gain: f64) -> Self {
        Self {
            gain,
            peak: usize::MAX,
            loss: 0.0,
        }
    }

    /// The real 1RM after training in `trained` weeks.
    fn max_kg(self, trained: usize) -> f64 {
        let rising = trained.min(self.peak) as f64;
        let falling = trained.saturating_sub(self.peak) as f64;
        START_KG * (1.0 + (self.gain * rising - self.loss * falling) / 100.0)
    }
}

/// What makes logs differ from the real 1RM.
#[derive(Clone, Copy)]
struct Habits {
    /// The standard deviation of strength from day to day, in percent.
    daily_percent: f64,
    /// The standard deviation of the error in rated reps left.
    rating_reps: f64,
    /// How much higher than the real RPE every rating is.
    rating_bias: f64,
    /// The chance to skip a workout.
    skips: f64,
    /// Weeks without any training.
    holiday: Option<(usize, usize)>,
    /// How much more than planned is on the bar, in percent.
    extra_weight: f64,
    weight_step: f64,
    /// How many more reps than average the lifter can do with a weight, in percent.
    extra_reps: f64,
}

/// Together with rounding, these make a week's estimated 1RM vary by about 2% for a lift
/// with two top sets a week. Tested 1RMs vary by 2.5% to 4.2% from one time to the next,
/// and ratings are off by about one rep. The README has the sources.
const TYPICAL: Habits = Habits {
    daily_percent: 2.5,
    rating_reps: 0.6,
    rating_bias: 0.0,
    skips: 0.0,
    holiday: None,
    extra_weight: 0.0,
    weight_step: 2.5,
    extra_reps: 0.0,
};

/// About 3% for a week.
const ERRATIC: Habits = Habits {
    daily_percent: 4.0,
    rating_reps: 1.2,
    ..TYPICAL
};

/// The same every day, and always right about the reps left.
const EXACT: Habits = Habits {
    daily_percent: 0.0,
    rating_reps: 0.0,
    weight_step: 0.5,
    ..TYPICAL
};

/// Random numbers that depend only on where they are used. Two lifters with the same
/// number then have the same good and bad days, even if one of them skips workouts.
struct Chance(u64);

impl Chance {
    fn at(lifter: u64, week: usize, day: Day, lift: usize) -> Self {
        let mut chance = Self(lifter);
        for part in [week as u64, day as u64, lift as u64] {
            chance.0 = chance.next() ^ part;
        }
        chance
    }

    /// SplitMix64.
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// At least 0 and less than 1.
    fn share(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// From a normal distribution around 0 with a standard deviation of 1.
    fn normal(&mut self) -> f64 {
        let (radius, angle) = (1.0 - self.share(), self.share());
        (-2.0 * radius.ln()).sqrt() * (TAU * angle).cos()
    }
}

/// The most reps possible with a weight, by Brzycki's formula. It is deliberately not the
/// app's own curve: with that one, the estimates would be right by definition.
fn most_reps(habits: Habits, weight_kg: f64, max_kg: f64) -> f64 {
    1.0 + 36.0 * (1.0 - weight_kg / max_kg) * (1.0 + habits.extra_reps / 100.0)
}

fn is_training(habits: Habits, lifter: u64, week: usize, day: Day) -> bool {
    let is_away = habits
        .holiday
        .is_some_and(|(first, last)| (first..=last).contains(&week));
    // A number no lift uses, because all lifts of a day are skipped together.
    !is_away && Chance::at(lifter, week, day, usize::MAX).share() >= habits.skips
}

// ---------------------------------------------------------------------------
// The gym: programs in the real database
// ---------------------------------------------------------------------------

/// One lifter's saved program, used in the same way as through the API.
struct Training<'a> {
    database: &'a Database,
    program: i64,
    lifter: u64,
    habits: Habits,
}

#[derive(Deserialize)]
struct PlannedTopSet {
    reps: u8,
    percent_of_one_rep_max: f64,
}

impl<'a> Training<'a> {
    fn start(database: &'a Database, settings: Value, lifter: u64, habits: Habits) -> Self {
        let settings: ProgramRequest = serde_json::from_value(settings).unwrap();
        let names = settings.exercises.iter().map(|plan| plan.name.as_str());
        let known = database.known_exercises(names).unwrap();
        let program = generate_program(&settings, &known).unwrap();
        let name = format!("Lifter {lifter}");
        let saved = database.save_program(&NewProgram { name, settings }, &program);
        Self {
            database,
            program: saved.unwrap().summary.id,
            lifter,
            habits,
        }
    }

    /// Does the top sets of a week and logs them. The weight is the planned percentage of
    /// `believed_kg` and how it goes depends on `real_kg`, both for each lift. Returns the
    /// number of workouts done.
    fn train(&self, week: usize, believed_kg: &[f64], real_kg: &[f64]) -> usize {
        let saved = self.database.program(self.program).unwrap().unwrap();
        let program: Value = serde_json::from_str(saved.program.get()).unwrap();
        let mut done = 0;
        for workout in program["weeks"][week - 1]["workouts"].as_array().unwrap() {
            let day = Day::deserialize(&workout["day"]).unwrap();
            if !is_training(self.habits, self.lifter, week, day) {
                continue;
            }
            done += 1;
            let lifts = workout["exercises"].as_array().unwrap();
            for (lift, planned) in lifts.iter().enumerate() {
                let exercise = planned["name"].as_str().unwrap().to_owned();
                match Option::<PlannedTopSet>::deserialize(&planned["top_set"]).unwrap() {
                    Some(top_set) => {
                        let maxes = (believed_kg[lift], real_kg[lift]);
                        let log = self.top_set(week, day, lift, exercise, &top_set, maxes);
                        self.database.log_top_set(self.program, &log).unwrap();
                    }
                    None => {
                        let log = NewRegularSetLog::deserialize(json!({
                            "week": week, "day": day, "exercise": exercise,
                            "performed_on": "2026-01-05", "weight_kg": 100, "sets_done": 2,
                            "reps": 3,
                        }));
                        let log = log.unwrap();
                        self.database.log_regular_sets(self.program, &log).unwrap();
                    }
                }
            }
        }
        done
    }

    fn top_set(
        &self,
        week: usize,
        day: Day,
        lift: usize,
        exercise: String,
        planned: &PlannedTopSet,
        (believed_kg, real_kg): (f64, f64),
    ) -> NewTopSetLog {
        let habits = self.habits;
        let mut chance = Chance::at(self.lifter, week, day, lift);
        let today_kg = real_kg * (1.0 + chance.normal() * habits.daily_percent / 100.0);
        let rating_error = chance.normal() * habits.rating_reps;

        let share = planned.percent_of_one_rep_max / 100.0 * (1.0 + habits.extra_weight / 100.0);
        let mut weight_kg = (believed_kg * share / habits.weight_step).round() * habits.weight_step;
        // Too heavy for a single rep: take weight off, as anyone would.
        while most_reps(habits, weight_kg, today_kg) < 1.0 {
            weight_kg -= habits.weight_step;
        }
        let possible = most_reps(habits, weight_kg, today_kg);
        let reps = planned.reps.min(possible as u8);
        let reps_left = possible - f64::from(reps) + rating_error;
        let rpe = (10.0 - reps_left + habits.rating_bias).clamp(1.0, 10.0);
        NewTopSetLog {
            week,
            day,
            exercise,
            performed_on: "2026-01-05".to_owned(),
            weight_kg,
            reps,
            rpe: (rpe * 2.0).round() / 2.0,
        }
    }

    fn suggestion(&self) -> Suggestion {
        self.database.progress(self.program).unwrap().suggestion
    }

    /// Adding a week the app suggested must always work.
    fn add_week(&self, after_week: usize, next: NextWeek) {
        let new = NewWeek { after_week, next };
        self.database.add_week(self.program, &new).unwrap();
    }

    fn off_target(&self) -> Option<OffTarget> {
        let adherence = self.database.adherence(self.program).unwrap().unwrap();
        adherence.off_target.into_iter().next()
    }
}

/// Runs a simulation for each lifter, spread over a few threads to save time. The results
/// are in the order of the lifters.
fn for_each_lifter<T: Send>(simulate: impl Fn(&Database, u64) -> T + Sync) -> Vec<T> {
    const THREADS: u64 = 4;
    let run = |thread: u64| {
        let database = Database::in_memory().unwrap();
        let first = thread * LIFTERS / THREADS;
        let last = (thread + 1) * LIFTERS / THREADS;
        (first..last)
            .map(|lifter| simulate(&database, lifter))
            .collect::<Vec<_>>()
    };
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS)
            .map(|thread| scope.spawn(move || run(thread)))
            .collect();
        let results = threads.into_iter().map(|thread| thread.join().unwrap());
        results.flatten().collect()
    })
}

/// The percentage of results that are `wanted`.
fn percent<T>(what: &str, results: &[T], wanted: impl Fn(&T) -> bool) -> f64 {
    let count = results.iter().filter(|result| wanted(result)).count();
    let percent = 100.0 * count as f64 / results.len() as f64;
    println!("{what}: {percent:.0}%");
    percent
}

// ---------------------------------------------------------------------------
// Emerging strategies: when to stop repeating a week
// ---------------------------------------------------------------------------

/// A single on Monday and five reps on Friday for each lift, at RPE 8.
fn week_to_repeat(lifts: &[&str]) -> Value {
    let exercises: Vec<Value> = lifts
        .iter()
        .map(|name| {
            json!({
                "name": name,
                "days": ["monday", "friday"],
                "top_sets": { "monday": { "reps": 1 }, "friday": { "reps": 5 } },
            })
        })
        .collect();
    json!({
        "method": "emerging_strategies",
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": exercises,
    })
}

/// Repeats a week until the app suggests an easier one, for at most `weeks` weeks.
/// Returns the week after which it did.
fn weeks_until_easier(
    database: &Database,
    lifter: u64,
    habits: Habits,
    lifts: &[(&str, Trend)],
    weeks: usize,
) -> Option<usize> {
    let names: Vec<&str> = lifts.iter().map(|&(name, _)| name).collect();
    let training = Training::start(database, week_to_repeat(&names), lifter, habits);
    let mut trained = 0;
    for week in 1..=weeks {
        let is_away = habits
            .holiday
            .is_some_and(|(first, last)| (first..=last).contains(&week));
        trained += usize::from(!is_away);
        // RPE sets the weight, so the bar follows the lifter's strength.
        let max_kg: Vec<f64> = lifts
            .iter()
            .map(|(_, trend)| trend.max_kg(trained))
            .collect();
        training.train(week, &max_kg, &max_kg);
        match training.suggestion() {
            Suggestion::EasierWeek => return Some(week),
            // This lifter moves on, whether or not the week's last workout was done.
            Suggestion::Repeat | Suggestion::FinishWeek => {}
            Suggestion::NewBlock => panic!("a new block before any easier week"),
        }
        if week < weeks {
            training.add_week(week, NextWeek::Repeat);
        }
    }
    None
}

/// Squats only, for every lifter.
fn squat_until_easier(habits: Habits, trend: Trend, weeks: usize) -> Vec<Option<usize>> {
    for_each_lifter(|database, lifter| {
        weeks_until_easier(database, lifter, habits, &[(SQUAT, trend)], weeks)
    })
}

/// How many were told to take an easier week by week `last`.
fn stopped_by(what: &str, stops: &[Option<usize>], last: usize) -> f64 {
    percent(
        &format!("{what}, easier week by week {last}"),
        stops,
        |stop| stop.is_some_and(|week| week <= last),
    )
}

/// Gains 1% a week and stops gaining after week 6.
const PEAKS: Trend = Trend {
    gain: 1.0,
    peak: 6,
    loss: 0.0,
};

/// Gets weaker after the peak, as when fatigue builds up.
const DECLINES: Trend = Trend { loss: 1.0, ..PEAKS };

/// How much a week's estimated 1RM varies while the real one stays the same, in percent.
fn weekly_spread(habits: Habits) -> f64 {
    const WEEKS: usize = 8;
    let variances = for_each_lifter(|database, lifter| {
        let training = Training::start(database, week_to_repeat(&[SQUAT]), lifter, habits);
        for week in 1..=WEEKS {
            training.train(week, &[START_KG], &[START_KG]);
            if week < WEEKS {
                training.add_week(week, NextWeek::Repeat);
            }
        }
        let progress = database.progress(training.program).unwrap();
        let weeks = &progress.lifts[0].weeks;
        let estimates = weeks.iter().map(|week| week.estimated_one_rep_max_kg);
        let average = estimates.clone().sum::<f64>() / weeks.len() as f64;
        let squares = estimates.map(|estimate| (estimate / average - 1.0).powi(2));
        squares.sum::<f64>() / (weeks.len() - 1) as f64
    });
    100.0 * (variances.iter().sum::<f64>() / variances.len() as f64).sqrt()
}

#[test]
fn the_logs_vary_as_much_as_real_ones() {
    // Otherwise the shares below say nothing about real logs.
    let typical = weekly_spread(TYPICAL);
    let erratic = weekly_spread(ERRATIC);
    println!("weekly estimates vary by {typical:.1}% and {erratic:.1}%");
    assert!((1.5..=2.0).contains(&typical));
    assert!((2.5..=3.2).contains(&erratic));
    assert!(weekly_spread(EXACT) < 0.5);
}

#[test]
fn someone_who_logs_exactly_gets_exact_advice() {
    let database = Database::in_memory().unwrap();
    let squat = |lifter, trend| weeks_until_easier(&database, lifter, EXACT, &[(SQUAT, trend)], 20);
    assert_eq!(squat(1, Trend::rising(1.0)), None);
    // Two weeks that are no better than two others. Weeks 8 and 9 are the first that
    // equal 6 and 7, and weeks 7 and 8 the first that are worse than 5 and 6.
    assert_eq!(squat(2, PEAKS), Some(9));
    assert_eq!(squat(3, DECLINES), Some(8));
}

#[test]
fn most_lifters_hear_about_a_stall_soon_after_it() {
    for (name, habits, most_early) in [("typical", TYPICAL, 20.0), ("erratic", ERRATIC, 33.0)] {
        for (trend, course) in [(PEAKS, "stalls"), (DECLINES, "declines")] {
            let stops = squat_until_easier(habits, trend, PEAKS.peak + 4);
            let what = format!("{name} lifter {course} after week 6");
            assert!(stopped_by(&what, &stops, PEAKS.peak - 1) <= most_early);
            assert!(stopped_by(&what, &stops, PEAKS.peak + 4) >= 85.0);
        }
    }
}

#[test]
fn missed_training_does_not_look_like_a_stall() {
    // Two weeks off cost no strength here, in line with reviews of training breaks.
    let holiday = Habits {
        holiday: Some((4, 5)),
        ..TYPICAL
    };
    let skips = Habits {
        skips: 0.2,
        ..TYPICAL
    };
    let all = squat_until_easier(TYPICAL, PEAKS, PEAKS.peak + 5);
    let all_early = stopped_by("trains every day", &all, PEAKS.peak - 1);
    for (what, habits, away) in [
        ("skips 1 in 5 workouts", skips, 0),
        ("2 weeks off", holiday, 2),
    ] {
        let stops = squat_until_easier(habits, PEAKS, PEAKS.peak + away + 5);
        assert!(stopped_by(what, &stops, PEAKS.peak + away - 1) <= all_early + 10.0);
        // It may take longer, because there is less to go by.
        assert!(stopped_by(what, &stops, PEAKS.peak + away + 5) >= 80.0);
    }
}

/// For this lifter the five reps point to another 1RM than the single, so a week without
/// one of them would look stronger or weaker if the app just took the average.
#[test]
fn a_missed_day_does_not_hide_steady_progress() {
    let habits = Habits {
        skips: 0.3,
        extra_reps: -35.0,
        ..EXACT
    };
    let stops = squat_until_easier(habits, Trend::rising(1.0), 12);
    assert_eq!(stopped_by("exact logs with missed days", &stops, 12), 0.0);
}

#[test]
fn someone_who_always_rates_too_high_or_low_still_hears_about_a_stall() {
    let honest = squat_until_easier(TYPICAL, DECLINES, PEAKS.peak + 4);
    let honest_early = stopped_by("honest ratings", &honest, PEAKS.peak - 1);
    for rating_bias in [-1.0, 1.0] {
        let habits = Habits {
            rating_bias,
            ..TYPICAL
        };
        let stops = squat_until_easier(habits, DECLINES, PEAKS.peak + 4);
        let what = format!("rates {rating_bias:+} RPE off");
        assert!(stopped_by(&what, &stops, PEAKS.peak - 1) <= honest_early + 10.0);
        assert!(stopped_by(&what, &stops, PEAKS.peak + 4) >= 85.0);
    }
}

#[test]
fn most_lifts_decide_what_to_do_with_the_week() {
    let rising = Trend::rising(1.0);
    let database = Database::in_memory().unwrap();
    let train = |lifter, trends: [Trend; 3]| {
        let lifts = [SQUAT, "Bench press", "Deadlift"];
        let lifts: Vec<_> = lifts.into_iter().zip(trends).collect();
        weeks_until_easier(&database, lifter, EXACT, &lifts, 14)
    };
    assert_eq!(train(1, [PEAKS, rising, rising]), None);
    assert_eq!(train(2, [PEAKS, rising, PEAKS]), Some(9));
}

#[test]
fn a_skipped_last_workout_only_matters_until_the_next_week() {
    let database = Database::in_memory().unwrap();
    let last_week_off = Habits {
        holiday: Some((2, 2)),
        ..EXACT
    };
    let training = Training::start(&database, week_to_repeat(&[SQUAT]), 1, last_week_off);
    let train = |week| training.train(week, &[START_KG], &[START_KG]);

    assert_eq!(train(1), 2);
    assert_eq!(training.suggestion(), Suggestion::Repeat);
    training.add_week(1, NextWeek::Repeat);
    assert_eq!(train(2), 0);
    assert_eq!(training.suggestion(), Suggestion::FinishWeek);
    training.add_week(2, NextWeek::Repeat);
    train(3);
    assert_eq!(training.suggestion(), Suggestion::Repeat);
}

/// A lifter who follows every suggestion for most of a year. Each block works for six
/// weeks. Easier weeks neither help nor cost strength, so the next block goes on from
/// there.
#[test]
fn following_every_suggestion_gives_sensible_blocks() {
    const WEEKS: usize = 40;
    struct Block {
        weeks: usize,
        easier_weeks: usize,
    }
    let years = for_each_lifter(|database, lifter| {
        let settings = week_to_repeat(&[SQUAT]);
        let training = Training::start(database, settings.clone(), lifter, TYPICAL);
        let mut blocks = vec![Block {
            weeks: 0,
            easier_weeks: 0,
        }];
        let mut is_easier = false;
        let mut start_kg = START_KG;
        for week in 1..=WEEKS {
            let block = blocks.last_mut().unwrap();
            if is_easier {
                block.easier_weeks += 1;
            } else {
                block.weeks += 1;
            }
            let max_kg = start_kg * PEAKS.max_kg(block.weeks) / START_KG;
            training.train(week, &[max_kg], &[max_kg]);
            let next = match training.suggestion() {
                Suggestion::Repeat => NextWeek::Repeat,
                Suggestion::EasierWeek => {
                    is_easier = true;
                    NextWeek::EasierWeek
                }
                Suggestion::NewBlock => {
                    is_easier = false;
                    start_kg = max_kg;
                    blocks.push(Block {
                        weeks: 0,
                        easier_weeks: 0,
                    });
                    let settings = serde_json::from_value(settings.clone()).unwrap();
                    NextWeek::NewBlock { settings }
                }
                Suggestion::FinishWeek => panic!("every workout was logged"),
            };
            training.add_week(week, next);
        }
        // The last one isn't over.
        blocks.pop();
        blocks
    });
    assert!(years.iter().all(|blocks| blocks.len() >= 2));

    let blocks: Vec<Block> = years.into_iter().flatten().collect();
    for block in &blocks {
        assert!(block.weeks >= 5, "too short to judge");
        let third = (block.weeks as f64 / 3.0).round() as usize;
        assert_eq!(block.easier_weeks, third);
    }
    let close = percent(
        "blocks of 5 to 10 weeks that work for 6",
        &blocks,
        |block| block.weeks <= PEAKS.peak + 4,
    );
    assert!(close >= 85.0);
}

/// A known limit, and not how it should be. The stall rule looks again after every week,
/// so chance gets many tries to stop a lift that still goes up. A better rule can only
/// lower these shares. Then lower the limits too, and update the README.
#[test]
fn known_limit_lifts_that_keep_going_up_are_often_stopped() {
    for (gain, by_week_6, by_week_12) in
        [(1.0, 33.0, 75.0), (0.5, 50.0, 100.0), (0.25, 70.0, 100.0)]
    {
        let stops = squat_until_easier(TYPICAL, Trend::rising(gain), 12);
        let what = format!("gains {gain}% every week");
        assert!(stopped_by(&what, &stops, 6) <= by_week_6);
        assert!(stopped_by(&what, &stops, 12) <= by_week_12);
    }
}

// ---------------------------------------------------------------------------
// Planned weeks: when the RPE is consistently off target
// ---------------------------------------------------------------------------

/// Someone who follows planned weeks with weights from an entered 1RM.
#[derive(Clone, Copy)]
struct Plan {
    habits: Habits,
    trend: Trend,
    /// How much higher than the real one the entered 1RM is, in percent.
    entered_too_high: f64,
}

const GOOD_PLAN: Plan = Plan {
    habits: TYPICAL,
    trend: Trend::rising(0.0),
    entered_too_high: 0.0,
};

const PLANNED_WEEKS: usize = 8;

/// The lift's advice after each of the weeks. Every lifter has their own exercise,
/// because 1RMs don't belong to a program.
fn advice_by_week(database: &Database, lifter: u64, plan: Plan) -> Vec<Option<OffTarget>> {
    let (training, entered_kg) = start_planned(database, lifter, plan);
    (1..=PLANNED_WEEKS)
        .map(|week| {
            training.train(week, &[entered_kg], &[plan.trend.max_kg(week)]);
            training.off_target()
        })
        .collect()
}

fn start_planned(database: &Database, lifter: u64, plan: Plan) -> (Training<'_>, f64) {
    let exercise = format!("Squat of lifter {lifter}");
    let mut settings = week_to_repeat(&[&exercise]);
    settings["method"] = json!("planned_weeks");
    let week = settings["weeks"][0].clone();
    settings["weeks"] = json!(vec![week; PLANNED_WEEKS]);
    let entered_kg = START_KG * (1.0 + plan.entered_too_high / 100.0);
    enter_max(database, &exercise, entered_kg);
    (
        Training::start(database, settings, lifter, plan.habits),
        entered_kg,
    )
}

fn enter_max(database: &Database, exercise: &str, weight_kg: f64) {
    let exercise = exercise.to_owned();
    let new = NewOneRepMax {
        exercise,
        weight_kg,
    };
    database.set_one_rep_max(&new).unwrap();
}

fn all_advice(plan: Plan) -> Vec<Vec<Option<OffTarget>>> {
    for_each_lifter(|database, lifter| advice_by_week(database, lifter, plan))
}

/// How many lifters were told within the first `weeks` that their sets are consistently
/// too hard, or too easy.
fn told_by(what: &str, advice: &[Vec<Option<OffTarget>>], weeks: usize, is_hard: bool) -> f64 {
    let direction = if is_hard { "too hard" } else { "too easy" };
    percent(
        &format!("{what}, {direction} by week {weeks}"),
        advice,
        |by_week| {
            let mut told = by_week[..weeks].iter().flatten();
            told.any(|lift| (lift.rpe_difference > 0.0) == is_hard)
        },
    )
}

/// How the app compared the weight and reps with the plan, each time it gave advice.
fn work(advice: &[Vec<Option<OffTarget>>]) -> Vec<Option<WorkDone>> {
    advice
        .iter()
        .flatten()
        .flatten()
        .map(|lift| lift.work)
        .collect()
}

#[test]
fn a_plan_that_fits_is_mostly_left_alone() {
    for (name, habits, most) in [("typical", TYPICAL, 5.0), ("erratic", ERRATIC, 10.0)] {
        let advice = all_advice(Plan {
            habits,
            ..GOOD_PLAN
        });
        let checks: Vec<_> = advice.into_iter().flatten().collect();
        let false_alarms = percent(
            &format!("{name} lifter, right 1RM, weeks with advice"),
            &checks,
            Option::is_some,
        );
        assert!(false_alarms <= most);
    }
}

#[test]
fn a_wrong_one_rep_max_is_noticed() {
    for entered_too_high in [10.0, -10.0] {
        let advice = all_advice(Plan {
            entered_too_high,
            ..GOOD_PLAN
        });
        let what = format!("1RM entered {entered_too_high:+}% off");
        let is_hard = entered_too_high > 0.0;
        assert!(told_by(&what, &advice, 4, is_hard) >= 90.0);
        assert_eq!(told_by(&what, &advice, PLANNED_WEEKS, !is_hard), 0.0);
        // Nobody should hear that doing more, or less, than planned explains it. Some
        // can't do all the reps when the 1RM is too high, so that counts as less.
        let wrong = if is_hard {
            WorkDone::More
        } else {
            WorkDone::Less
        };
        assert!(!work(&advice).contains(&Some(wrong)));
    }
}

#[test]
fn someone_who_outgrows_the_plan_is_told() {
    let advice = all_advice(Plan {
        trend: Trend::rising(1.0),
        ..GOOD_PLAN
    });
    let what = "gains 1% a week with the same 1RM entered";
    assert!(told_by(what, &advice, PLANNED_WEEKS, false) >= 90.0);
    assert!(told_by(what, &advice, PLANNED_WEEKS, true) <= 5.0);
}

#[test]
fn someone_who_changes_the_weights_is_not_told_they_followed_the_plan() {
    for extra_weight in [7.5, -7.5] {
        let habits = Habits {
            extra_weight,
            ..TYPICAL
        };
        let advice = all_advice(Plan {
            habits,
            ..GOOD_PLAN
        });
        let what = format!("{extra_weight:+}% weight");
        assert!(told_by(&what, &advice, 4, extra_weight > 0.0) >= 85.0);
        let work = work(&advice);
        let (right, wrong) = if extra_weight > 0.0 {
            (WorkDone::More, WorkDone::Less)
        } else {
            (WorkDone::Less, WorkDone::More)
        };
        percent(&format!("{what}, seen as {right:?}"), &work, |&work| {
            work == Some(right)
        });
        // Missed reps with too much weight can't be compared with the plan.
        assert!(!work.contains(&Some(wrong)));
        assert!(!work.contains(&Some(WorkDone::AsPlanned)));
    }
}

/// The app can't tell ratings that are always off from a wrong 1RM, so it has to bring it
/// up. That is why it suggests checking the ratings first.
#[test]
fn someone_who_rates_everything_too_hard_is_told() {
    let habits = Habits {
        rating_bias: 1.5,
        ..TYPICAL
    };
    let advice = all_advice(Plan {
        habits,
        ..GOOD_PLAN
    });
    assert!(told_by("rates 1.5 RPE too high", &advice, PLANNED_WEEKS, true) >= 90.0);
    let as_planned = percent("of those, lifted as planned", &work(&advice), |&work| {
        work == Some(WorkDone::AsPlanned)
    });
    assert!(as_planned >= 95.0);
}

#[test]
fn following_the_advice_on_rpe_solves_it() {
    for entered_too_high in [10.0, -10.0] {
        let plan = Plan {
            entered_too_high,
            ..GOOD_PLAN
        };
        let results = for_each_lifter(|database, lifter| {
            let (training, mut entered_kg) = start_planned(database, lifter, plan);
            let mut changed_in = None;
            for week in 1..=PLANNED_WEEKS {
                training.train(week, &[entered_kg], &[START_KG]);
                let Some(lift) = training.off_target() else {
                    continue;
                };
                // The advice looks back 3 workouts, so give the new weights 2 weeks.
                if changed_in.is_some_and(|changed| week < changed + 2) {
                    continue;
                }
                let estimates = database.estimated_one_rep_maxes().unwrap();
                let estimate = estimates.iter().find(|max| max.exercise == lift.exercise);
                // Very easy sets give no estimate. Then the advice is to add a little.
                entered_kg = estimate.map_or(entered_kg * 1.05, |max| max.weight_kg);
                enter_max(database, &lift.exercise, entered_kg);
                changed_in = Some(week);
            }
            (entered_kg / START_KG, training.off_target().is_some())
        });
        let what = format!("1RM entered {entered_too_high:+}% off, then corrected");
        let close = percent(&format!("{what}, within 5%"), &results, |&(share, _)| {
            (share - 1.0).abs() <= 0.05
        });
        assert!(close >= 75.0);
        // At least 9 in 10 were off before. Being told again isn't wrong when the 1RM is
        // still a few percent too low, as after a careful first step.
        let still_off = percent(&format!("{what}, still off target"), &results, |r| r.1);
        assert!(still_off <= 45.0);
    }
}
