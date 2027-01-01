//! Compares what was logged with what was planned: the share of sets done, and how far
//! the RPE was from its target.

use serde::Serialize;
use serde_json::Value;
use workout_core::{Day, Goal};

use crate::coverage::small;
use crate::database::{Database, invalid_column, lookup_name};
use crate::logs::{ExerciseLog, exercises_in, items, planned_sets};

/// Sets without exact reps should leave one to three, which is this RPE.
const FLEXIBLE_RPE: (f64, f64) = (7.0, 9.0);

/// How many of a lift's latest logged RPEs must all be off target, and by how much, to
/// call it consistent. One is off by chance often enough, because people misjudge the reps
/// they have left by about one on average.
pub(crate) const RPES_TO_JUDGE: usize = 3;
pub(crate) const MIN_RPE_DIFFERENCE: f64 = 1.0;

/// How far the weight can be from the planned percentage of the 1RM, in points, and still
/// count as planned. A step on the bar can be more, and then counts instead.
pub(crate) const PERCENT_TOLERANCE: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Adherence {
    /// The last workout with a log. Workouts after it aren't due yet, so they are left
    /// out. `None` if nothing is logged.
    pub last_workout: Option<LastWorkout>,
    /// The weeks up to that workout. Each has its exercises in the order of the plan.
    pub weeks: Vec<Vec<LiftAdherence>>,
    /// The lifts whose latest logged RPEs were all too high or all too low.
    pub off_target: Vec<OffTarget>,
}

/// A lift that is consistently harder or easier than planned.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OffTarget {
    pub exercise: String,
    /// The logged RPE minus the target, on average over the latest workouts.
    pub rpe_difference: f64,
    /// How many workouts that is.
    pub workouts: usize,
    /// How the top sets compared with the plan. `None` if that isn't known, such as
    /// without a 1RM.
    pub work: Option<WorkDone>,
    /// Whether speed and technique limit the lift, so that it shouldn't be taken to
    /// failure to check the RPE.
    pub is_fast: bool,
}

/// The weight and reps of top sets, compared with the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkDone {
    /// A lower weight or fewer reps, and nothing more than planned.
    Less,
    AsPlanned,
    /// A higher weight or more reps, and nothing less than planned.
    More,
}

/// One logged RPE that has a target.
pub(crate) struct RpeLog {
    pub(crate) difference: f64,
    top_set: Option<TopSetWork>,
}

/// How much more than planned a top set was.
struct TopSetWork {
    reps: f64,
    /// In kg.
    weight: f64,
    /// The planned percentage of the 1RM.
    planned_percent: f64,
    planned_reps: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LastWorkout {
    /// Counted from 1.
    pub week: usize,
    pub day: Day,
}

/// An exercise in one week.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftAdherence {
    pub exercise: String,
    /// With top sets.
    pub planned_sets: u32,
    /// Never more than planned in any workout, so that extra sets in one don't hide
    /// missing sets in another.
    pub sets_done: u32,
    pub extra_sets: u32,
    /// Planned sets without a log. They may have been skipped or not written down.
    pub sets_not_logged: u32,
    /// The logged RPE minus the target, on average. `None` without a logged RPE that has
    /// a target.
    pub rpe_difference: Option<f64>,
    /// How many logged RPEs that is the average of.
    pub rpe_count: u32,
}

impl Database {
    /// How the logs of a saved program compare with its plan, if there is one with this
    /// id.
    pub fn adherence(&self, id: i64) -> rusqlite::Result<Option<Adherence>> {
        let Some(saved) = self.program(id)? else {
            return Ok(None);
        };
        let program: Value =
            serde_json::from_str(saved.program.get()).map_err(|error| invalid_column(4, error))?;
        let logs = self.program_logs(id)?;
        let Some(last) = logs.last_workout() else {
            return Ok(Some(Adherence {
                last_workout: None,
                weeks: Vec::new(),
                off_target: Vec::new(),
            }));
        };
        // In the order of the workouts, for each lift in the order of the plan.
        let mut rpes: Vec<(String, Vec<RpeLog>)> = Vec::new();
        let weeks = items(&program["weeks"])
            .iter()
            .zip(1..)
            .take_while(|&(_, number)| number <= last.0)
            .map(|(week, number)| {
                let mut lifts: Vec<LiftAdherence> = Vec::new();
                for (day, planned) in exercises_in(week) {
                    if (number, day) > last {
                        continue;
                    }
                    let name = planned["name"].as_str().unwrap_or_default();
                    let index = lifts
                        .iter()
                        .position(|lift| lookup_name(&lift.exercise) == lookup_name(name))
                        .unwrap_or_else(|| {
                            lifts.push(LiftAdherence::new(name));
                            lifts.len() - 1
                        });
                    let log = logs.find(number, day, planned);
                    if let Some(rpe) = log.as_ref().and_then(|log| rpe_log(planned, log)) {
                        lifts[index].add_rpe(rpe.difference);
                        let known = rpes
                            .iter_mut()
                            .find(|(other, _)| lookup_name(other) == lookup_name(name));
                        match known {
                            Some((_, rpes)) => rpes.push(rpe),
                            None => rpes.push((name.to_owned(), vec![rpe])),
                        }
                    }
                    lifts[index].add(planned, log);
                }
                lifts
            })
            .collect();
        let (week, day) = last;
        Ok(Some(Adherence {
            last_workout: Some(LastWorkout { week, day }),
            weeks,
            off_target: self.off_target(rpes)?,
        }))
    }

    fn off_target(&self, rpes: Vec<(String, Vec<RpeLog>)>) -> rusqlite::Result<Vec<OffTarget>> {
        let maxes = self.one_rep_maxes_by_name()?;
        let step = self.settings()?.weight_increment_kg;
        let mut off_target = Vec::new();
        for (exercise, rpes) in rpes {
            let latest = &rpes[rpes.len().saturating_sub(RPES_TO_JUDGE)..];
            let is_all = |is_off: fn(f64) -> bool| latest.iter().all(|rpe| is_off(rpe.difference));
            let is_consistent =
                is_all(|rpe| rpe >= MIN_RPE_DIFFERENCE) || is_all(|rpe| rpe <= -MIN_RPE_DIFFERENCE);
            if latest.len() < RPES_TO_JUDGE || !is_consistent {
                continue;
            }
            let max = maxes.get(&lookup_name(&exercise)).copied();
            let goal = self.exercise(&exercise)?.map(|exercise| exercise.goal);
            off_target.push(OffTarget {
                rpe_difference: average(latest.iter().map(|rpe| rpe.difference)),
                workouts: latest.len(),
                work: work_done(latest, max, step),
                is_fast: matches!(goal, Some(Goal::Competition | Goal::MaxPower)),
                exercise,
            });
        }
        Ok(off_target)
    }
}

/// Compares the logged RPE of an exercise with its target, if it has both.
pub(crate) fn rpe_log(planned: &Value, log: &ExerciseLog) -> Option<RpeLog> {
    match log {
        ExerciseLog::TopSet(log) => {
            let top_set = &planned["top_set"];
            let planned_reps = small(&top_set["reps"])?;
            Some(RpeLog {
                difference: log.rpe - f64::from(small(&top_set["rpe"])?),
                top_set: small(&top_set["percent_of_one_rep_max"]).map(|percent| TopSetWork {
                    reps: log.reps.into(),
                    weight: log.weight_kg,
                    planned_percent: percent.into(),
                    planned_reps: planned_reps.into(),
                }),
            })
        }
        ExerciseLog::Regular(log) => {
            let is_flexible =
                planned["reps"].is_null() && planned["percent_of_one_rep_max"].is_null();
            let rpe = log.last_set_rpe.filter(|_| is_flexible)?;
            let (least, most) = FLEXIBLE_RPE;
            Some(RpeLog {
                difference: rpe - rpe.clamp(least, most),
                top_set: None,
            })
        }
    }
}

/// How the top sets compared with the plan, going by a 1RM and the smallest step between
/// weights in kg. More weight with fewer reps, or the reverse, can't be compared.
fn work_done(rpes: &[RpeLog], one_rep_max: Option<f64>, step: f64) -> Option<WorkDone> {
    let max = one_rep_max?;
    let sets: Vec<&TopSetWork> = rpes
        .iter()
        .map(|rpe| rpe.top_set.as_ref())
        .collect::<Option<_>>()?;
    let percent = average(
        sets.iter()
            .map(|set| 100.0 * set.weight / max - set.planned_percent),
    );
    let reps = average(sets.iter().map(|set| set.reps - set.planned_reps));
    let tolerance = PERCENT_TOLERANCE.max(100.0 * step / max);
    let is_more = percent > tolerance || reps >= 0.5;
    let is_less = percent < -tolerance || reps <= -0.5;
    match (is_more, is_less) {
        (true, true) => None,
        (true, false) => Some(WorkDone::More),
        (false, true) => Some(WorkDone::Less),
        (false, false) => Some(WorkDone::AsPlanned),
    }
}

/// The average of at least one number.
fn average(numbers: impl ExactSizeIterator<Item = f64>) -> f64 {
    let count = numbers.len() as f64;
    numbers.sum::<f64>() / count
}

impl LiftAdherence {
    pub(crate) fn new(exercise: &str) -> Self {
        Self {
            exercise: exercise.to_owned(),
            planned_sets: 0,
            sets_done: 0,
            extra_sets: 0,
            sets_not_logged: 0,
            rpe_difference: None,
            rpe_count: 0,
        }
    }

    /// Adds the sets of one workout.
    pub(crate) fn add(&mut self, planned: &Value, log: Option<ExerciseLog>) {
        let sets = planned_sets(planned).unwrap_or(0);
        let has_top_set = planned["top_set"].is_object();
        match log {
            None => {
                let sets = u32::from(sets) + u32::from(has_top_set);
                self.planned_sets += sets;
                self.sets_not_logged += sets;
            }
            Some(ExerciseLog::TopSet(log)) => {
                self.add_sets(1, Some(1));
                self.add_sets(sets, log.dropsets_done.or(log.backoff_sets_done));
            }
            Some(ExerciseLog::Regular(log)) => {
                self.add_sets(sets, Some(log.sets_done));
            }
        }
    }

    /// `done` is `None` if it isn't logged.
    fn add_sets(&mut self, planned: u8, done: Option<u8>) {
        self.planned_sets += u32::from(planned);
        match done {
            Some(done) => {
                self.sets_done += u32::from(done.min(planned));
                self.extra_sets += u32::from(done.saturating_sub(planned));
            }
            None => self.sets_not_logged += u32::from(planned),
        }
    }

    pub(crate) fn add_rpe(&mut self, difference: f64) {
        let earlier = self.rpe_difference.unwrap_or(0.0) * f64::from(self.rpe_count);
        self.rpe_count += 1;
        self.rpe_difference = Some((earlier + difference) / f64::from(self.rpe_count));
    }
}
