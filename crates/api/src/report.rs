//! Reports how each block of a saved program went: whether it was done, whether it was as
//! hard as planned, and whether the lifts got stronger. They are kept apart, because a
//! plan that wasn't followed can't be judged by its result.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use workout_core::{BlockWeek, Day, Outcome, Phase, strength_change, weekly_estimates};

use crate::adherence::{
    LiftAdherence, MIN_RPE_DIFFERENCE, PERCENT_TOLERANCE, RPES_TO_JUDGE, rpe_log,
};
use crate::coverage::{planned_groups, small};
use crate::database::{Database, invalid_column, lookup_name};
use crate::heaviness::done_sets;
use crate::logs::{ExerciseLog, ProgramLogs, exercises_in, items, round_estimate};

/// The share of the plan that must be done for its result to say something about it, in
/// percent. No study gives a limit. This is a choice.
const MIN_FOLLOWED_PERCENT: f64 = 80.0;

/// How far apart the average reps of the top sets at the start and the end of a block can
/// be before their estimates are hard to compare. People differ in how many reps they can
/// do at a percentage.
const MAX_REPS_APART: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// The blocks with logs, oldest first. A program with planned weeks is one block.
    pub blocks: Vec<BlockReport>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BlockReport {
    /// Counted from 1.
    pub number: usize,
    pub first_week: usize,
    pub last_week: usize,
    /// If not, only the workouts up to the last logged one count.
    pub is_finished: bool,

    /// How many workouts should have been done by now.
    pub workouts: usize,
    /// Those of them without any log.
    pub missed_workouts: Vec<MissedWorkout>,
    /// Whether enough was done to judge the plan by its result.
    pub is_followed: bool,
    pub effort: BlockEffort,
    pub result: BlockResult,
    #[serde(flatten)]
    pub total: Work,
    /// In the order of the plan.
    pub lifts: Vec<LiftReport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MissedWorkout {
    pub week: usize,
    pub day: Day,
}

/// How hard a block was compared with its target RPEs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockEffort {
    /// Too few logged RPEs have a target.
    Unknown,
    Easier,
    AsPlanned,
    Harder,
}

/// What most lifts with a clear change did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockResult {
    /// No lift has enough weeks with an estimate.
    Unknown,
    Up,
    /// No lift changed clearly.
    Unclear,
    /// As many lifts went up as down.
    Mixed,
    Down,
}

/// What was done of one lift or of all of them.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Work {
    pub planned_sets: u32,
    /// Never more than planned in any workout.
    pub sets_done: u32,
    pub extra_sets: u32,
    /// Planned sets without a log.
    pub sets_not_logged: u32,
    /// The logged sets times reps times weight, in percent of the planned ones. It can be
    /// over 100. `None` without a 1RM, or when the plan has no percentages.
    pub volume_percent: Option<f64>,
    /// How many times a logged weight could be compared with the plan.
    pub weights_compared: u32,
    /// How many of them were clearly lighter.
    pub lighter: u32,
    /// The logged RPE minus the target, on average.
    pub rpe_difference: Option<f64>,
    pub rpe_count: u32,
    /// How many of the RPEs were at least 1 above the target, and at least 1 below it.
    pub harder: u32,
    pub easier: u32,
    #[serde(skip)]
    volume: Volume,
}

/// Reps times the percentage of the 1RM, added up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Volume {
    planned: f64,
    done: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftReport {
    pub exercise: String,
    #[serde(flatten)]
    pub work: Work,
    /// Whether the 1RM was entered or changed after the block began. The weights were then
    /// perhaps planned with another one.
    pub is_one_rep_max_newer: bool,
    /// `None` without a logged top set that gives an estimate.
    pub strength: Option<LiftStrength>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftStrength {
    pub weeks: Vec<WeekEstimate>,
    /// The average of the first two weeks and of the last two. These and the next two are
    /// `None` with fewer than four weeks.
    pub first_kg: Option<f64>,
    pub last_kg: Option<f64>,
    pub change_percent: Option<f64>,
    pub outcome: Option<Outcome>,
    /// Whether the top sets at the end had clearly more or fewer reps than at the start,
    /// so that part of the change may come from that.
    pub is_other_reps: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeekEstimate {
    /// Counted from 1, from the start of the program.
    pub week: usize,
    pub estimated_one_rep_max_kg: f64,
}

/// What the report needs to know about a 1RM.
struct KnownMax {
    weight_kg: f64,
    /// Such as `2026-12-24`.
    updated_on: String,
}

/// A block's weeks, with their numbers counted from 1.
struct Block<'a> {
    number: usize,
    weeks: Vec<(usize, &'a Value)>,
    is_finished: bool,
}

impl Database {
    /// How the blocks of a saved program went, if there is one with this id.
    pub fn report(&self, id: i64) -> rusqlite::Result<Option<Report>> {
        let Some(saved) = self.program(id)? else {
            return Ok(None);
        };
        let program: Value =
            serde_json::from_str(saved.program.get()).map_err(|error| invalid_column(4, error))?;
        let logs = self.program_logs(id)?;
        let Some(last) = logs.last_workout() else {
            return Ok(Some(Report { blocks: Vec::new() }));
        };
        let maxes = self
            .one_rep_maxes()?
            .into_iter()
            .map(|max| {
                let known = KnownMax {
                    weight_kg: max.weight_kg,
                    updated_on: max.updated_at.chars().take(10).collect(),
                };
                (lookup_name(&max.exercise), known)
            })
            .collect();
        let step = self.settings()?.weight_increment_kg;
        let blocks = blocks(&program, last)
            .iter()
            .filter_map(|block| report_block(block, last, &logs, &maxes, step))
            .collect();
        Ok(Some(Report { blocks }))
    }
}

/// Splits a program into its blocks. `last` is the last workout with a log.
fn blocks(program: &Value, last: (usize, Day)) -> Vec<Block<'_>> {
    let mut blocks: Vec<Block<'_>> = Vec::new();
    let mut is_open_ended = false;
    for (number, week) in (1..).zip(items(&program["weeks"])) {
        let place = BlockWeek::deserialize(&week["block"]).ok();
        // Another week can follow until the block has easier weeks.
        is_open_ended = place.is_some_and(|place| place.phase == Phase::Development);
        let block = place.map_or(1, |place| place.number);
        match blocks.last_mut() {
            Some(current) if current.number == block => current.weeks.push((number, week)),
            _ => blocks.push(Block {
                number: block,
                weeks: vec![(number, week)],
                // Starting the next block ends it.
                is_finished: true,
            }),
        }
    }
    if let Some(current) = blocks.last_mut() {
        let end = current.weeks.last().and_then(|&(number, week)| {
            let (day, _) = exercises_in(week).last()?;
            Some((number, day))
        });
        current.is_finished = !is_open_ended && end == Some(last);
    }
    blocks
}

/// Reports one block, or nothing if none of it is logged.
fn report_block(
    block: &Block<'_>,
    last: (usize, Day),
    logs: &ProgramLogs,
    maxes: &HashMap<String, KnownMax>,
    step: f64,
) -> Option<BlockReport> {
    let mut lifts: Vec<Lift> = Vec::new();
    // Whether each workout has a log.
    let mut workouts: BTreeMap<(usize, Day), bool> = BTreeMap::new();
    for &(week, planned_week) in &block.weeks {
        for (day, planned) in exercises_in(planned_week) {
            if !block.is_finished && (week, day) > last {
                continue;
            }
            let name = planned["name"].as_str().unwrap_or_default();
            let index = lifts
                .iter()
                .position(|lift| lookup_name(&lift.sets.exercise) == lookup_name(name))
                .unwrap_or_else(|| {
                    lifts.push(Lift::new(name));
                    lifts.len() - 1
                });
            let log = logs.find(week, day, planned);
            *workouts.entry((week, day)).or_default() |= log.is_some();
            let max = maxes.get(&lookup_name(name)).map(|max| max.weight_kg);
            lifts[index].add(week, day, planned, log, max, step);
        }
    }
    let started_on = lifts
        .iter()
        .filter_map(|lift| lift.started_on.as_deref())
        .min()?
        .to_owned();

    let lifts: Vec<LiftReport> = lifts
        .into_iter()
        .map(|lift| {
            let max = maxes.get(&lookup_name(&lift.sets.exercise));
            let is_newer = max.is_some_and(|max| max.updated_on > started_on);
            lift.report(is_newer)
        })
        .collect();
    let total = Work::sum(lifts.iter().map(|lift| &lift.work));
    // A 1RM that was raised after the block makes its weights look too light.
    let steady = Work::sum(
        lifts
            .iter()
            .filter(|lift| !lift.is_one_rep_max_newer)
            .map(|lift| &lift.work),
    );
    let missed_workouts = workouts
        .iter()
        .filter(|&(_, is_logged)| !is_logged)
        .map(|(&(week, day), _)| MissedWorkout { week, day })
        .collect();
    Some(BlockReport {
        number: block.number,
        first_week: block.weeks.first()?.0,
        last_week: block.weeks.last()?.0,
        is_finished: block.is_finished,
        workouts: workouts.len(),
        missed_workouts,
        is_followed: 100.0 * f64::from(total.sets_done)
            >= MIN_FOLLOWED_PERCENT * f64::from(total.planned_sets)
            && steady
                .volume_percent
                .is_none_or(|percent| percent >= MIN_FOLLOWED_PERCENT),
        effort: effort(&total),
        result: result(&lifts),
        total,
        lifts,
    })
}

fn effort(total: &Work) -> BlockEffort {
    match total.rpe_difference {
        Some(difference) if total.rpe_count as usize >= RPES_TO_JUDGE => {
            if difference >= MIN_RPE_DIFFERENCE {
                BlockEffort::Harder
            } else if difference <= -MIN_RPE_DIFFERENCE {
                BlockEffort::Easier
            } else {
                BlockEffort::AsPlanned
            }
        }
        _ => BlockEffort::Unknown,
    }
}

fn result(lifts: &[LiftReport]) -> BlockResult {
    let outcomes: Vec<Outcome> = lifts
        .iter()
        .filter_map(|lift| lift.strength.as_ref()?.outcome)
        .collect();
    let count = |outcome| outcomes.iter().filter(|&&other| other == outcome).count();
    let (up, down) = (count(Outcome::Up), count(Outcome::Down));
    if outcomes.is_empty() {
        BlockResult::Unknown
    } else if up + down == 0 {
        BlockResult::Unclear
    } else if up == down {
        BlockResult::Mixed
    } else if up > down {
        BlockResult::Up
    } else {
        BlockResult::Down
    }
}

impl Work {
    fn sum<'a>(parts: impl Iterator<Item = &'a Work>) -> Self {
        let mut total = Self::default();
        let mut differences = 0.0;
        for part in parts {
            total.planned_sets += part.planned_sets;
            total.sets_done += part.sets_done;
            total.extra_sets += part.extra_sets;
            total.sets_not_logged += part.sets_not_logged;
            total.weights_compared += part.weights_compared;
            total.lighter += part.lighter;
            total.rpe_count += part.rpe_count;
            total.harder += part.harder;
            total.easier += part.easier;
            total.volume.planned += part.volume.planned;
            total.volume.done += part.volume.done;
            differences += part.rpe_difference.unwrap_or(0.0) * f64::from(part.rpe_count);
        }
        total.rpe_difference =
            (total.rpe_count > 0).then(|| differences / f64::from(total.rpe_count));
        total.volume_percent = total.volume.percent();
        total
    }
}

impl Volume {
    fn percent(self) -> Option<f64> {
        (self.planned > 0.0).then(|| 100.0 * self.done / self.planned)
    }
}

/// One lift while its workouts are added up.
struct Lift {
    sets: LiftAdherence,
    work: Work,
    started_on: Option<String>,
    /// The estimated 1RMs of each week.
    estimates: BTreeMap<usize, BTreeMap<Day, f64>>,
    /// The reps of the top sets they come from.
    reps: BTreeMap<usize, Vec<u8>>,
}

impl Lift {
    fn new(exercise: &str) -> Self {
        Self {
            sets: LiftAdherence::new(exercise),
            work: Work::default(),
            started_on: None,
            estimates: BTreeMap::new(),
            reps: BTreeMap::new(),
        }
    }

    /// Adds what was planned and logged for one workout. `max` is the 1RM and `step` the
    /// smallest step between weights, in kg.
    fn add(
        &mut self,
        week: usize,
        day: Day,
        planned: &Value,
        log: Option<ExerciseLog<'_>>,
        max: Option<f64>,
        step: f64,
    ) {
        if let Some(rpe) = log.as_ref().and_then(|log| rpe_log(planned, log)) {
            self.sets.add_rpe(rpe.difference);
            self.work.harder += u32::from(rpe.difference >= MIN_RPE_DIFFERENCE);
            self.work.easier += u32::from(rpe.difference <= -MIN_RPE_DIFFERENCE);
        }
        if let Some(max) = max {
            self.add_weights(planned, log.as_ref(), max, step);
        }
        if let Some(log) = &log {
            let date = match log {
                ExerciseLog::TopSet(log) => &log.performed_on,
                ExerciseLog::Regular(log) => &log.performed_on,
            };
            if self.started_on.as_ref().is_none_or(|first| date < first) {
                self.started_on = Some(date.clone());
            }
        }
        if let Some(ExerciseLog::TopSet(log)) = &log
            && let Some(estimate) = log.estimated_one_rep_max_kg
        {
            self.estimates
                .entry(week)
                .or_default()
                .insert(day, estimate);
            self.reps.entry(week).or_default().push(log.reps);
        }
        self.sets.add(planned, log);
    }

    fn add_weights(&mut self, planned: &Value, log: Option<&ExerciseLog<'_>>, max: f64, step: f64) {
        let (weight, percent) = match log {
            // Bodyweight alone has no percentage.
            Some(ExerciseLog::Regular(log)) if log.weight_kg == 0.0 => return,
            Some(ExerciseLog::Regular(log)) => {
                (log.weight_kg, small(&planned["percent_of_one_rep_max"]))
            }
            Some(ExerciseLog::TopSet(log)) => (
                log.weight_kg,
                small(&planned["top_set"]["percent_of_one_rep_max"]),
            ),
            None => (0.0, None),
        };
        if let Some(percent) = percent {
            let tolerance = PERCENT_TOLERANCE.max(100.0 * step / max);
            self.work.weights_compared += 1;
            self.work.lighter += u32::from(100.0 * weight / max < f64::from(percent) - tolerance);
        }
        for group in planned_groups(planned) {
            if let Some(percent) = group.percent_of_one_rep_max {
                self.work.volume.planned +=
                    f64::from(group.sets) * f64::from(group.reps) * f64::from(percent);
            }
        }
        for done in log.map_or(Vec::new(), |log| done_sets(log, planned)) {
            if let Some(weight) = done.weight_kg {
                self.work.volume.done +=
                    f64::from(done.sets) * f64::from(done.reps) * 100.0 * weight / max;
            }
        }
    }

    fn report(self, is_one_rep_max_newer: bool) -> LiftReport {
        let strength = self.strength();
        let sets = self.sets;
        LiftReport {
            exercise: sets.exercise,
            work: Work {
                planned_sets: sets.planned_sets,
                sets_done: sets.sets_done,
                extra_sets: sets.extra_sets,
                sets_not_logged: sets.sets_not_logged,
                rpe_difference: sets.rpe_difference,
                rpe_count: sets.rpe_count,
                volume_percent: self.work.volume.percent(),
                ..self.work
            },
            is_one_rep_max_newer,
            strength,
        }
    }

    fn strength(&self) -> Option<LiftStrength> {
        if self.estimates.is_empty() {
            return None;
        }
        let by_day: Vec<BTreeMap<Day, f64>> = self.estimates.values().cloned().collect();
        // Every week here has an estimate.
        let estimates: Vec<f64> = weekly_estimates(&by_day).into_iter().flatten().collect();
        let change = strength_change(&estimates);
        let reps: Vec<&Vec<u8>> = self.reps.values().collect();
        let average_reps = |weeks: &[&Vec<u8>]| {
            let all: Vec<f64> = weeks
                .iter()
                .copied()
                .flatten()
                .copied()
                .map(f64::from)
                .collect();
            all.iter().sum::<f64>() / all.len() as f64
        };
        Some(LiftStrength {
            weeks: self
                .estimates
                .keys()
                .zip(&estimates)
                .map(|(&week, &estimate)| WeekEstimate {
                    week,
                    estimated_one_rep_max_kg: round_estimate(estimate),
                })
                .collect(),
            first_kg: change.map(|change| round_estimate(change.first)),
            last_kg: change.map(|change| round_estimate(change.last)),
            change_percent: change.map(|change| change.percent),
            outcome: change.map(|change| change.outcome),
            is_other_reps: change.is_some()
                && (average_reps(&reps[..2]) - average_reps(&reps[reps.len() - 2..])).abs()
                    >= MAX_REPS_APART,
        })
    }
}
