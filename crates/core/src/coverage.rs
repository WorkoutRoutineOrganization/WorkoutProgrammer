//! Which muscles and qualities sets train.
//!
//! The limits here are simplifications. Research supports a gradual change with load
//! and effort, and has no exact point where a set starts to train a quality.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::goal::Goal;
use crate::intensity::{MIN_ENDURANCE_REPS, most_reps};
use crate::mobility::MobilityMinutes;

/// The least weight for a set that trains max strength, as a percentage of the 1RM.
const MIN_STRENGTH_PERCENT: u8 = 80;

/// The most reps in a set that trains max strength.
const MAX_STRENGTH_REPS: u8 = 5;

/// The fewest reps in a set that counts for building muscle.
const MIN_GROWTH_REPS: u8 = 5;

/// The most reps still possible after a set that counts for building muscle.
const MAX_GROWTH_REPS_LEFT: f64 = 5.0;

/// The same for a set that trains strength endurance.
const MAX_ENDURANCE_REPS_LEFT: f64 = 5.0;

/// How much of a set counts for a muscle that only assists.
const INDIRECT_SHARE: f64 = 0.5;

/// The muscle groups that are counted, from head to toe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Muscle {
    FrontDelts,
    SideDelts,
    RearDelts,
    Chest,
    /// With the trapezius.
    UpperBack,
    Lats,
    Biceps,
    Triceps,
    Abs,
    LowerBack,
    Glutes,
    Quads,
    Hamstrings,
    Adductors,
    Calves,
}

impl Muscle {
    pub const ALL: [Self; 15] = [
        Self::FrontDelts,
        Self::SideDelts,
        Self::RearDelts,
        Self::Chest,
        Self::UpperBack,
        Self::Lats,
        Self::Biceps,
        Self::Triceps,
        Self::Abs,
        Self::LowerBack,
        Self::Glutes,
        Self::Quads,
        Self::Hamstrings,
        Self::Adductors,
        Self::Calves,
    ];
}

/// The muscles that an exercise trains.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Muscles {
    #[serde(default, rename = "direct_muscles")]
    pub direct: Vec<Muscle>,
    /// Those that only assist.
    #[serde(default, rename = "indirect_muscles")]
    pub indirect: Vec<Muscle>,
}

/// Equal sets of one exercise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetGroup {
    pub sets: u8,
    pub reps: u8,
    pub percent_of_one_rep_max: Option<u8>,
    /// How many more reps would have been possible. Left out, it is estimated from the
    /// percentage and the reps.
    pub reps_left: Option<f64>,
    /// Whether they follow a volume top set. These are for building muscle even when
    /// they have few reps, because the short rests keep them hard.
    pub are_dropsets: bool,
}

/// Numbers of sets. One set can train several qualities, so they can add up to more
/// than `sets`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct SetCounts {
    pub sets: f64,
    pub max_strength: f64,
    pub max_power: f64,
    pub hypertrophy: f64,
    pub strength_endurance: f64,
    /// Sets that are too light for max strength and too easy to build much muscle.
    pub other: f64,
}

/// What a number of sets trained, such as those of one week.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Coverage {
    /// Every set counted once.
    pub total: SetCounts,
    /// The sets for each muscle, where those that it only assists in count as half.
    /// Every muscle is there, also without sets.
    pub muscles: BTreeMap<Muscle, SetCounts>,
    /// Counted in minutes, and never as sets.
    pub mobility: MobilityMinutes,
}

impl Default for Coverage {
    fn default() -> Self {
        Self {
            total: SetCounts::default(),
            muscles: Muscle::ALL
                .map(|muscle| (muscle, SetCounts::default()))
                .into(),
            mobility: MobilityMinutes::default(),
        }
    }
}

impl Coverage {
    /// Adds sets of an exercise with this goal and these muscles.
    pub fn add(&mut self, goal: Goal, muscles: &Muscles, group: SetGroup) {
        let counts = count(goal, group);
        self.total.add(counts, 1.0);
        for (muscles, share) in [(&muscles.direct, 1.0), (&muscles.indirect, INDIRECT_SHARE)] {
            for muscle in muscles {
                self.muscles.entry(*muscle).or_default().add(counts, share);
            }
        }
    }
}

impl SetCounts {
    fn add(&mut self, other: Self, share: f64) {
        self.sets += other.sets * share;
        self.max_strength += other.max_strength * share;
        self.max_power += other.max_power * share;
        self.hypertrophy += other.hypertrophy * share;
        self.strength_endurance += other.strength_endurance * share;
        self.other += other.other * share;
    }
}

fn count(goal: Goal, group: SetGroup) -> SetCounts {
    // Speed and technique limit these lifts, so the muscles aren't loaded as heavily, or
    // tired as much, as the percentage says.
    let is_fast = matches!(goal, Goal::Competition | Goal::MaxPower);
    let is_heavy = group.reps <= MAX_STRENGTH_REPS
        && group
            .percent_of_one_rep_max
            .is_some_and(|percent| percent >= MIN_STRENGTH_PERCENT);
    let reps_left = group.reps_left.or(group
        .percent_of_one_rep_max
        .map(|percent| f64::from(most_reps(percent)) - f64::from(group.reps)));
    let is_hard = group.are_dropsets
        || group.reps >= MIN_GROWTH_REPS
            && reps_left.is_some_and(|left| left <= MAX_GROWTH_REPS_LEFT);
    let is_long = group.reps >= MIN_ENDURANCE_REPS
        && reps_left.is_some_and(|left| left <= MAX_ENDURANCE_REPS_LEFT);

    let sets = f64::from(group.sets);
    let sets_if = |trains: bool| if trains { sets } else { 0.0 };
    SetCounts {
        sets,
        max_strength: sets_if(!is_fast && is_heavy),
        max_power: sets_if(is_fast),
        hypertrophy: sets_if(!is_fast && is_hard),
        strength_endurance: sets_if(!is_fast && is_long),
        other: sets_if(!is_fast && !is_heavy && !is_hard),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(reps: u8, percent: Option<u8>, reps_left: Option<f64>) -> SetGroup {
        SetGroup {
            sets: 4,
            reps,
            percent_of_one_rep_max: percent,
            reps_left,
            are_dropsets: false,
        }
    }

    /// The names of the qualities that get sets.
    fn trained(goal: Goal, group: SetGroup) -> Vec<&'static str> {
        let counts = count(goal, group);
        [
            ("strength", counts.max_strength),
            ("power", counts.max_power),
            ("growth", counts.hypertrophy),
            ("endurance", counts.strength_endurance),
            ("other", counts.other),
        ]
        .into_iter()
        .filter(|(_, sets)| *sets > 0.0)
        .map(|(name, _)| name)
        .collect()
    }

    #[test]
    fn load_and_effort_decide_what_slow_lifts_train() {
        let slow = |reps, percent, left| trained(Goal::GeneralStrength, group(reps, percent, left));
        assert_eq!(slow(3, Some(80), None), ["strength"]);
        assert_eq!(slow(5, Some(84), Some(2.0)), ["strength", "growth"]);
        assert_eq!(slow(8, Some(80), Some(1.0)), ["growth"]);
        assert_eq!(slow(10, None, Some(2.0)), ["growth"]);
        // About 18 reps are possible at 64%.
        assert_eq!(slow(6, Some(64), None), ["other"]);
        assert_eq!(slow(14, Some(64), None), ["growth"]);
        assert_eq!(slow(3, Some(79), Some(1.0)), ["other"]);
    }

    #[test]
    fn long_hard_sets_also_train_endurance() {
        let curl = |reps, left| trained(Goal::Bodybuilding, group(reps, None, Some(left)));
        assert_eq!(curl(14, 2.0), ["growth"]);
        assert_eq!(curl(15, 2.0), ["growth", "endurance"]);
        assert_eq!(curl(20, 6.0), ["other"]);
        // Logged by mistake or for fun, but still limited by speed and technique.
        assert_eq!(
            trained(Goal::Competition, group(15, None, Some(1.0))),
            ["power"]
        );
    }

    #[test]
    fn fast_lifts_train_power_at_any_weight() {
        for goal in [Goal::Competition, Goal::MaxPower] {
            assert_eq!(trained(goal, group(1, Some(95), None)), ["power"]);
            assert_eq!(trained(goal, group(5, Some(65), None)), ["power"]);
        }
    }

    #[test]
    fn dropsets_build_muscle_with_few_reps() {
        let dropsets = SetGroup {
            are_dropsets: true,
            ..group(4, Some(76), None)
        };
        assert_eq!(trained(Goal::GeneralStrength, dropsets), ["growth"]);
    }

    #[test]
    fn assisting_muscles_get_half_of_each_set() {
        let muscles = Muscles {
            direct: vec![Muscle::Chest],
            indirect: vec![Muscle::Triceps],
        };
        let mut coverage = Coverage::default();
        for _ in 0..2 {
            coverage.add(Goal::GeneralStrength, &muscles, group(3, Some(85), None));
        }
        assert_eq!(coverage.total.max_strength, 8.0);
        assert_eq!(coverage.muscles[&Muscle::Chest].max_strength, 8.0);
        assert_eq!(coverage.muscles[&Muscle::Triceps].max_strength, 4.0);
        assert_eq!(coverage.muscles[&Muscle::Quads], SetCounts::default());
        assert_eq!(coverage.muscles.len(), Muscle::ALL.len());
    }

    #[test]
    fn every_quality_adds_up_for_each_muscle() {
        let muscles = Muscles {
            direct: vec![Muscle::Chest],
            indirect: vec![Muscle::Triceps],
        };
        // Together these train every quality.
        let mut coverage = Coverage::default();
        for (goal, group) in [
            (Goal::GeneralStrength, group(5, Some(84), Some(2.0))),
            (Goal::MaxPower, group(3, Some(85), None)),
            (Goal::Bodybuilding, group(15, None, Some(2.0))),
            (Goal::GeneralStrength, group(6, Some(64), None)),
        ] {
            coverage.add(goal, &muscles, group);
            coverage.add(goal, &muscles, group);
        }
        let expected = |share: f64| SetCounts {
            sets: 32.0 * share,
            max_strength: 8.0 * share,
            max_power: 8.0 * share,
            hypertrophy: 16.0 * share,
            strength_endurance: 8.0 * share,
            other: 8.0 * share,
        };
        assert_eq!(coverage.total, expected(1.0));
        assert_eq!(coverage.muscles[&Muscle::Chest], expected(1.0));
        assert_eq!(coverage.muscles[&Muscle::Triceps], expected(0.5));
    }
}
