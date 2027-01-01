//! Reviews of a program's design, as planned. Logs don't change them.
//!
//! Reads programs as plain JSON, because saved ones may not fit today's types.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use workout_core::{
    Day, Design, DesignWeek, DesignWorkout, Intensity, Lift, Program, ProgramGoal, Review, review,
};

use crate::coverage::planned_groups;
use crate::database::{Database, invalid_column};
use crate::exercises::Exercise;
use crate::logs::items;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProgramReview {
    #[serde(flatten)]
    pub review: Review,
    /// Exercises that aren't in the exercise list, so that it isn't known what they train.
    pub not_reviewed: BTreeSet<String>,
    /// Exercises in the list without muscles, which no muscle's numbers include.
    pub without_muscles: BTreeSet<String>,
}

impl Database {
    pub fn review_plan(
        &self,
        program: &Program,
        goal: Option<ProgramGoal>,
    ) -> rusqlite::Result<ProgramReview> {
        let program = serde_json::to_value(program)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        self.review(&program, goal)
    }

    /// Reviews a saved program, if there is one with this id.
    pub fn review_program(
        &self,
        id: i64,
        goal: Option<ProgramGoal>,
    ) -> rusqlite::Result<Option<ProgramReview>> {
        let Some(saved) = self.program(id)? else {
            return Ok(None);
        };
        let program: Value =
            serde_json::from_str(saved.program.get()).map_err(|error| invalid_column(4, error))?;
        self.review(&program, goal).map(Some)
    }

    fn review(
        &self,
        program: &Value,
        goal: Option<ProgramGoal>,
    ) -> rusqlite::Result<ProgramReview> {
        let weeks = items(&program["weeks"]);
        // Earlier blocks of emerging strategies are over, and can't be changed.
        let last_block = weeks.last().and_then(block_number);
        let mut known: HashMap<&str, Option<Exercise>> = HashMap::new();
        let mut design = Design {
            weeks: Vec::new(),
            is_emerging: last_block.is_some(),
        };
        for (week, number) in weeks.iter().zip(1..) {
            if block_number(week) != last_block {
                continue;
            }
            let mut workouts = Vec::new();
            for workout in items(&week["workouts"]) {
                let Ok(day) = Day::deserialize(&workout["day"]) else {
                    continue;
                };
                let mut lifts = Vec::new();
                for planned in items(&workout["exercises"]) {
                    let name = planned["name"].as_str().unwrap_or_default();
                    if !known.contains_key(name) {
                        known.insert(name, self.exercise(name)?);
                    }
                    if let Some(exercise) = &known[name] {
                        lifts.push(Lift {
                            name: name.to_owned(),
                            goal: exercise.goal,
                            muscles: exercise.muscles.clone(),
                            groups: planned_groups(planned),
                        });
                    }
                }
                workouts.push(DesignWorkout { day, lifts });
            }
            design.weeks.push(DesignWeek {
                number,
                is_easy: is_easy(week),
                workouts,
            });
        }

        let names_where = |is_wanted: fn(&Option<Exercise>) -> bool| {
            known
                .iter()
                .filter(|(_, exercise)| is_wanted(exercise))
                .map(|(name, _)| (*name).to_owned())
                .collect()
        };
        Ok(ProgramReview {
            review: review(&design, goal),
            not_reviewed: names_where(Option::is_none),
            without_muscles: names_where(|exercise| {
                exercise.as_ref().is_some_and(|Exercise { muscles, .. }| {
                    muscles.direct.is_empty() && muscles.indirect.is_empty()
                })
            }),
        })
    }
}

/// The week's block, if the program follows emerging strategies.
fn block_number(week: &Value) -> Option<u64> {
    week["block"]["number"].as_u64()
}

/// Whether a week is light, as the ones between blocks always are.
fn is_easy(week: &Value) -> bool {
    let intensity = Intensity::deserialize(&week["intensity"]).ok();
    matches!(intensity, Some(Intensity::Light | Intensity::LightPlus))
}
