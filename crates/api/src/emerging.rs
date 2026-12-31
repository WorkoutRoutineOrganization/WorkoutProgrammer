//! Programs that follow emerging strategies. They start with one week, and the user adds
//! the next: the same week again, an easier one, or the first of a new block. The app
//! follows the 1RMs estimated from logged top sets and suggests which, but never
//! decides.

use std::collections::BTreeMap;
use std::fmt;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use workout_core::{
    BlockWeek, Day, LiftState, MAX_WEEKS, Method, Phase, ProgramRequest, RequestError,
    generate_easier_week, generate_program, lift_state, weekly_estimates,
};

use crate::database::{Database, invalid_column, lookup_name, to_json};
use crate::logs::{json_name, round_estimate};
use crate::programs::SavedProgram;
use crate::top_sets::TopSetLog;

/// Easier weeks take about a third as long as the block before them.
const BLOCK_WEEKS_PER_EASIER_WEEK: f64 = 3.0;

/// A week to add to the end of a program.
#[derive(Debug, Clone, Deserialize)]
pub struct NewWeek {
    /// The number of weeks the user saw, so that sending this twice adds only one.
    pub after_week: usize,
    #[serde(flatten)]
    pub next: NextWeek,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "next", rename_all = "snake_case")]
pub enum NextWeek {
    /// The block's week again.
    Repeat,
    EasierWeek,
    /// A week to repeat from now on.
    NewBlock {
        settings: ProgramRequest,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Suggestion {
    /// The last workout of the week has no log yet.
    FinishWeek,
    Repeat,
    EasierWeek,
    NewBlock,
}

/// How a program that follows emerging strategies is going.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    pub block: BlockWeek,
    /// How often this block's week has been planned so far.
    pub block_weeks: usize,
    pub easier_weeks: usize,
    /// How many easier weeks suit a block of this length.
    pub suggested_easier_weeks: usize,
    pub suggestion: Suggestion,
    /// The exercises with a logged top set that gives an estimate.
    pub lifts: Vec<LiftProgress>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftProgress {
    pub exercise: String,
    /// In this block. `None` if the lift has no top sets in it.
    pub state: Option<LiftState>,
    /// The weeks with an estimate, in every block.
    pub weeks: Vec<LiftWeek>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftWeek {
    /// Counted from 1.
    pub week: usize,
    pub block: usize,
    pub estimated_one_rep_max_kg: f64,
}

#[derive(Debug)]
pub enum WeekError {
    NoProgram,
    NotEmerging,
    WeeksChanged,
    TooManyWeeks,
    RepeatAfterEasier,
    NotLastWeek,
    FirstWeek,
    HasLogs,
    Request(RequestError),
    Database(rusqlite::Error),
}

impl fmt::Display for WeekError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProgram => {
                write!(f, "That program doesn't exist. It may have been deleted.")
            }
            Self::NotEmerging => write!(
                f,
                "All weeks of this program were planned in advance. Only programs that follow emerging strategies can change."
            ),
            Self::WeeksChanged => write!(
                f,
                "This program's weeks have changed since you opened it. Load it again."
            ),
            Self::TooManyWeeks => write!(f, "A program can have at most {MAX_WEEKS} weeks."),
            Self::RepeatAfterEasier => write!(
                f,
                "After an easier week, start a new block. It can have the same week as before."
            ),
            Self::NotLastWeek => write!(f, "Only the last week can be removed."),
            Self::FirstWeek => write!(f, "A program needs at least one week."),
            Self::HasLogs => write!(f, "This week has logs, so it can't be removed."),
            Self::Request(error) => error.fmt(f),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for WeekError {}

impl From<rusqlite::Error> for WeekError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl From<RequestError> for WeekError {
    fn from(error: RequestError) -> Self {
        Self::Request(error)
    }
}

/// The weeks of a saved program. They are plain JSON, so that the ones that are
/// already there stay exactly as they were.
struct Weeks {
    weeks: Vec<Value>,
    /// One for each week.
    blocks: Vec<BlockWeek>,
}

impl Weeks {
    fn read(saved: &SavedProgram) -> Result<Self, WeekError> {
        #[derive(Deserialize)]
        struct Program {
            weeks: Vec<Value>,
        }
        let Program { weeks } =
            serde_json::from_str(saved.program.get()).map_err(|error| invalid_column(4, error))?;
        let blocks = weeks
            .iter()
            .map(|week| BlockWeek::deserialize(&week["block"]).ok())
            .collect::<Option<Vec<_>>>()
            .filter(|blocks| !blocks.is_empty())
            .ok_or(WeekError::NotEmerging)?;
        Ok(Self { weeks, blocks })
    }

    fn last_block(&self) -> BlockWeek {
        self.blocks[self.blocks.len() - 1]
    }

    /// The numbers of the weeks in a block and phase, counted from 1.
    fn numbers(&self, block: BlockWeek) -> impl Iterator<Item = usize> {
        (1..)
            .zip(&self.blocks)
            .filter(move |&(_, &other)| other == block)
            .map(|(week, _)| week)
    }

    /// Replaces the weeks in the database, if there are still `expected` of them.
    fn save(
        &self,
        connection: &Connection,
        program_id: i64,
        expected: usize,
    ) -> Result<(), WeekError> {
        let program = serde_json::json!({ "weeks": self.weeks });
        let changed = connection.execute(
            "UPDATE programs SET program = ?2
             WHERE id = ?1 AND json_array_length(program, '$.weeks') = ?3",
            params![program_id, to_json(&program)?, expected as i64],
        )?;
        if changed == 0 {
            return Err(WeekError::WeeksChanged);
        }
        Ok(())
    }
}

impl Database {
    /// Adds a week to the end of a program, and returns the whole program.
    pub fn add_week(&self, id: i64, new: &NewWeek) -> Result<SavedProgram, WeekError> {
        let saved = self.program(id)?.ok_or(WeekError::NoProgram)?;
        let mut weeks = Weeks::read(&saved)?;
        let count = weeks.weeks.len();
        if new.after_week != count {
            return Err(WeekError::WeeksChanged);
        }
        if count >= MAX_WEEKS {
            return Err(WeekError::TooManyWeeks);
        }
        let last = weeks.last_block();

        let mut block_settings = None;
        let (week, block) = match &new.next {
            NextWeek::Repeat => {
                if last.phase != Phase::Development {
                    return Err(WeekError::RepeatAfterEasier);
                }
                (weeks.weeks[count - 1].clone(), last)
            }
            NextWeek::EasierWeek => {
                let settings: ProgramRequest = serde_json::from_str(saved.settings.get())
                    .map_err(|error| invalid_column(3, error))?;
                let known = self.known_exercises(names(&settings))?;
                let week = generate_easier_week(&settings, &known)?;
                let block = BlockWeek {
                    phase: Phase::Easier,
                    ..last
                };
                (to_value(&week)?, block)
            }
            NextWeek::NewBlock { settings } => {
                let settings = ProgramRequest {
                    method: Method::EmergingStrategies,
                    ..settings.clone()
                };
                let known = self.known_exercises(names(&settings))?;
                let program = generate_program(&settings, &known)?;
                block_settings = Some(to_json(&settings)?);
                let block = BlockWeek {
                    number: last.number + 1,
                    phase: Phase::Development,
                };
                (to_value(&program.weeks[0])?, block)
            }
        };
        let mut week = week;
        week["block"] = to_value(&block)?;
        weeks.weeks.push(week);

        {
            let mut connection = self.connection();
            let transaction = connection.transaction()?;
            weeks.save(&transaction, id, count)?;
            if let Some(settings) = block_settings {
                transaction.execute(
                    "INSERT INTO program_blocks (program_id, number, settings) VALUES (?1, ?2, ?3)",
                    params![id, block.number as i64, settings],
                )?;
            }
            transaction.commit()?;
        }
        self.program(id)?.ok_or(WeekError::NoProgram)
    }

    /// Takes back the last week of a program, for when it was added by mistake. Weeks
    /// with logs stay. Returns the whole program.
    pub fn remove_week(&self, id: i64, week: usize) -> Result<SavedProgram, WeekError> {
        let saved = self.program(id)?.ok_or(WeekError::NoProgram)?;
        let mut weeks = Weeks::read(&saved)?;
        let count = weeks.weeks.len();
        if week != count {
            return Err(WeekError::NotLastWeek);
        }
        if count == 1 {
            return Err(WeekError::FirstWeek);
        }
        weeks.weeks.pop();
        weeks.blocks.pop();

        {
            let mut connection = self.connection();
            let transaction = connection.transaction()?;
            if has_logs(&transaction, id, week, None)? || has_mobility_logs(&transaction, id, week)?
            {
                return Err(WeekError::HasLogs);
            }
            weeks.save(&transaction, id, count)?;
            transaction.execute(
                "DELETE FROM program_blocks WHERE program_id = ?1 AND number > ?2",
                params![id, weeks.last_block().number as i64],
            )?;
            transaction.commit()?;
        }
        self.program(id)?.ok_or(WeekError::NoProgram)
    }

    /// Follows the lifts of a program and suggests what to do after its last week.
    pub fn progress(&self, id: i64) -> Result<Progress, WeekError> {
        let saved = self.program(id)?.ok_or(WeekError::NoProgram)?;
        let weeks = Weeks::read(&saved)?;
        let count = weeks.weeks.len();
        let block = weeks.last_block();
        let is_finished = {
            let days = weeks.weeks[count - 1]["workouts"].as_array();
            let last_day = days
                .and_then(|workouts| workouts.last())
                .and_then(|workout| Day::deserialize(&workout["day"]).ok());
            has_logs(&self.connection(), id, count, last_day)?
        };
        // Half a week of logs could hide a stall or look like one.
        let judged_weeks = if is_finished { count } else { count - 1 };

        // In the order of their first logs.
        let mut exercises: Vec<(String, Vec<TopSetLog>)> = Vec::new();
        for log in self.program_top_sets(id)? {
            if log.estimated_one_rep_max_kg.is_none() {
                continue;
            }
            let name = lookup_name(&log.exercise);
            match exercises.iter_mut().find(|(other, _)| *other == name) {
                Some((_, logs)) => logs.push(log),
                None => exercises.push((name, vec![log])),
            }
        }
        let lifts: Vec<LiftProgress> = exercises
            .into_iter()
            .map(|(_, logs)| follow_lift(&weeks, judged_weeks, &logs))
            .collect();

        let development = BlockWeek {
            phase: Phase::Development,
            ..block
        };
        let easier = BlockWeek {
            phase: Phase::Easier,
            ..block
        };
        let block_weeks = weeks.numbers(development).count();
        let easier_weeks = weeks.numbers(easier).count();
        let suggested_easier_weeks =
            ((block_weeks as f64 / BLOCK_WEEKS_PER_EASIER_WEEK).round() as usize).max(1);

        let has_state = |state| {
            lifts
                .iter()
                .filter(|lift| lift.state == Some(state))
                .count()
        };
        let suggestion = if !is_finished {
            Suggestion::FinishWeek
        } else if block.phase == Phase::Easier {
            if easier_weeks < suggested_easier_weeks {
                Suggestion::EasierWeek
            } else {
                Suggestion::NewBlock
            }
        } else if has_state(LiftState::Stalled) > has_state(LiftState::Progressing) {
            Suggestion::EasierWeek
        } else {
            Suggestion::Repeat
        };
        Ok(Progress {
            block,
            block_weeks,
            easier_weeks,
            suggested_easier_weeks,
            suggestion,
            lifts,
        })
    }
}

/// Follows one lift through the weeks that are repeated in each block. Its state goes by
/// the last block, up to the week `judged_weeks`.
fn follow_lift(weeks: &Weeks, judged_weeks: usize, logs: &[TopSetLog]) -> LiftProgress {
    let last = weeks.last_block().number;
    let mut lift = LiftProgress {
        exercise: logs[logs.len() - 1].exercise.clone(),
        state: None,
        weeks: Vec::new(),
    };
    for number in 1..=last {
        let block = BlockWeek {
            number,
            phase: Phase::Development,
        };
        let numbers: Vec<usize> = weeks.numbers(block).collect();
        let by_day: Vec<BTreeMap<Day, f64>> = numbers
            .iter()
            .map(|&week| {
                logs.iter()
                    .filter(|log| log.week == week)
                    .filter_map(|log| Some((log.day, log.estimated_one_rep_max_kg?)))
                    .collect()
            })
            .collect();
        let estimates: Vec<(usize, f64)> = numbers
            .into_iter()
            .zip(weekly_estimates(&by_day))
            .filter_map(|(week, estimate)| Some((week, estimate?)))
            .collect();
        if number == last && !estimates.is_empty() {
            let judged: Vec<f64> = estimates
                .iter()
                .filter(|&&(week, _)| week <= judged_weeks)
                .map(|&(_, estimate)| estimate)
                .collect();
            lift.state = Some(lift_state(&judged));
        }
        lift.weeks
            .extend(estimates.into_iter().map(|(week, estimate)| LiftWeek {
                week,
                block: number,
                estimated_one_rep_max_kg: round_estimate(estimate),
            }));
    }
    lift
}

/// Whether any mobility drill of a week is logged. It isn't a reason to call the week
/// finished.
fn has_mobility_logs(
    connection: &Connection,
    program_id: i64,
    week: usize,
) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM mobility_logs WHERE program_id = ?1 AND week = ?2)",
        params![program_id, week as i64],
        |row| row.get(0),
    )
}

/// Whether a week of a program has any logged sets, on `day` if it is given.
fn has_logs(
    connection: &Connection,
    program_id: i64,
    week: usize,
    day: Option<Day>,
) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM top_set_logs
                        WHERE program_id = ?1 AND week = ?2 AND day = coalesce(?3, day))
             OR EXISTS (SELECT 1 FROM regular_set_logs
                        WHERE program_id = ?1 AND week = ?2 AND day = coalesce(?3, day))",
        params![program_id, week as i64, day.map(json_name).transpose()?],
        |row| row.get(0),
    )
}

fn names(settings: &ProgramRequest) -> impl Iterator<Item = &str> {
    settings.exercises.iter().map(|plan| plan.name.as_str())
}

fn to_value(value: &impl Serialize) -> rusqlite::Result<Value> {
    serde_json::to_value(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}
