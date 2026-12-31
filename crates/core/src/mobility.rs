//! Mobility drills after the lifts. Each position has three drills, from assisted to
//! loaded.
//!
//! The drills, their order and the doses are coaching conventions. The README has the
//! research behind them, and where there is none.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::coverage::Muscle;
use crate::program::Day;

const HOLD_SETS: u8 = 2;
const HOLD_SECONDS: u8 = 60;

const SLOW_SETS: u8 = 3;
const SLOW_REPS: u8 = 8;
/// Three seconds down and one up.
const SECONDS_PER_SLOW_REP: u8 = 4;

/// A joint moving in one direction, or several that move together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    /// The knees over the toes.
    Ankles,
    DeepSquat,
    HipsApart,
    /// The back leg of a lunge.
    HipsFront,
    /// Bending forward at the hips with straight legs.
    Hamstrings,
    /// The arms above the head.
    Overhead,
}

/// How far a drill is on the way from easy to hard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// With support from a rack, a bench, a strap or the floor.
    Assisted,
    Bodyweight,
    Loaded,
}

/// A position to work on, with the same drill on each of its days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobilityPlan {
    pub position: Position,
    pub step: Step,
    pub days: BTreeSet<Day>,
}

/// What to do for one position. Programs are saved with all of it, so that they stay
/// the same when the drills change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Drill {
    pub position: Position,
    pub step: Step,
    pub name: &'static str,
    /// How to do it, in a sentence or two.
    pub cue: &'static str,
    pub sets: u8,
    /// The slow reps in each set, or `None` for a hold.
    pub reps: Option<u8>,
    /// How long a set takes, for one side if it is done for each.
    pub seconds_per_set: u8,
    pub per_side: bool,
}

/// How long the positions and the muscles they stretch are worked on, in minutes. Only
/// one side counts for drills that are done for each side.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MobilityMinutes {
    /// Every position is there, also without drills.
    pub positions: BTreeMap<Position, f64>,
    /// Every muscle is there. Two positions that stretch the same one add up.
    pub muscles: BTreeMap<Muscle, f64>,
}

impl Position {
    pub const ALL: [Self; 6] = [
        Self::Ankles,
        Self::DeepSquat,
        Self::HipsApart,
        Self::HipsFront,
        Self::Hamstrings,
        Self::Overhead,
    ];

    /// The muscles that are stretched, of those that are counted.
    pub fn muscles(self) -> &'static [Muscle] {
        match self {
            Self::Ankles => &[Muscle::Calves],
            Self::DeepSquat => &[Muscle::Glutes, Muscle::Adductors],
            Self::HipsApart => &[Muscle::Adductors],
            Self::HipsFront => &[Muscle::Quads],
            Self::Hamstrings => &[Muscle::Hamstrings],
            Self::Overhead => &[Muscle::Lats, Muscle::Chest],
        }
    }
}

/// The name used in messages, before "mobility".
impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ankles => "ankle",
            Self::DeepSquat => "deep squat",
            Self::HipsApart => "hips apart",
            Self::HipsFront => "front of the hips",
            Self::Hamstrings => "hamstring",
            Self::Overhead => "overhead",
        })
    }
}

impl Step {
    pub const ALL: [Self; 3] = [Self::Assisted, Self::Bodyweight, Self::Loaded];
}

/// The drill for a position at a step.
pub fn drill(position: Position, step: Step) -> Drill {
    use Position::{Ankles, DeepSquat, Hamstrings, HipsApart, HipsFront, Overhead};
    use Step::{Assisted, Bodyweight, Loaded};

    const HOLD: bool = false;
    const SLOW: bool = true;
    const BOTH: bool = false;
    const EACH: bool = true;
    let (is_slow, per_side, name, cue) = match (position, step) {
        (Ankles, Assisted) => (
            HOLD,
            EACH,
            "Knee-to-wall lunge, holding a rack",
            "Push the front knee past the toes with the heel down. Hold on to take weight off the leg.",
        ),
        (Ankles, Bodyweight) => (
            HOLD,
            EACH,
            "Knee-to-wall lunge",
            "Push the front knee past the toes and keep the heel down.",
        ),
        (Ankles, Loaded) => (
            HOLD,
            EACH,
            "Weighted knee-to-wall lunge",
            "Rest a dumbbell or kettlebell on the front knee, and keep the heel down.",
        ),
        (DeepSquat, Assisted) => (
            HOLD,
            BOTH,
            "Squat hold, holding a rack",
            "Sit as deep as you can with the heels down. Pull on the rack to stay upright.",
        ),
        (DeepSquat, Bodyweight) => (
            HOLD,
            BOTH,
            "Squat hold",
            "Sit as deep as you can with the heels down.",
        ),
        (DeepSquat, Loaded) => (
            HOLD,
            BOTH,
            "Goblet squat hold",
            "Hold a weight at the chest and sit as deep as you can with the heels down.",
        ),
        (HipsApart, Assisted) => (
            HOLD,
            EACH,
            "Side lunge, hands on a bench",
            "Sit toward one heel with the other leg straight. Lean on the bench as much as you need.",
        ),
        (HipsApart, Bodyweight) => (
            HOLD,
            EACH,
            "Cossack squat hold",
            "Sit toward one heel with the other leg straight to the side.",
        ),
        (HipsApart, Loaded) => (
            SLOW,
            EACH,
            "Goblet Cossack squat",
            "Hold a weight at the chest. Take 3 seconds down and 1 up.",
        ),
        (HipsFront, Assisted) => (
            HOLD,
            EACH,
            "Half-kneeling hip stretch, holding a bench",
            "Tuck the hips under, then shift forward until the front of the back hip stretches.",
        ),
        (HipsFront, Bodyweight) => (
            HOLD,
            EACH,
            "Half-kneeling stretch, back foot on a bench",
            "Tuck the hips under and stay tall.",
        ),
        (HipsFront, Loaded) => (
            SLOW,
            EACH,
            "Slow split squat, back foot on a bench",
            "Go as deep as you can. Take 3 seconds down and 1 up.",
        ),
        (Hamstrings, Assisted) => (
            HOLD,
            EACH,
            "Lying leg raise with a strap",
            "Lie on your back and pull one straight leg up with the strap.",
        ),
        (Hamstrings, Bodyweight) => (
            HOLD,
            BOTH,
            "Standing forward fold",
            "Bend at the hips and let the arms hang, with the legs almost straight.",
        ),
        (Hamstrings, Loaded) => (
            SLOW,
            BOTH,
            "Slow straight-leg deadlift",
            "Go as low as you can. Take 3 seconds down and 1 up.",
        ),
        (Overhead, Assisted) => (
            HOLD,
            BOTH,
            "Bar hang, feet on the floor",
            "Let the feet carry as much weight as you need.",
        ),
        (Overhead, Bodyweight) => (
            HOLD,
            BOTH,
            "Dead hang",
            "Relax the shoulders. Take short breaks if your grip gives out.",
        ),
        (Overhead, Loaded) => (
            SLOW,
            BOTH,
            "Slow, light pullover",
            "Lie on a bench and lower the weight behind your head. Take 3 seconds down and 1 up.",
        ),
    };
    let (sets, reps, seconds_per_set) = if is_slow {
        (SLOW_SETS, Some(SLOW_REPS), SLOW_REPS * SECONDS_PER_SLOW_REP)
    } else {
        (HOLD_SETS, None, HOLD_SECONDS)
    };
    Drill {
        position,
        step,
        name,
        cue,
        sets,
        reps,
        seconds_per_set,
        per_side,
    }
}

impl Default for MobilityMinutes {
    fn default() -> Self {
        Self {
            positions: Position::ALL.map(|position| (position, 0.0)).into(),
            muscles: Muscle::ALL.map(|muscle| (muscle, 0.0)).into(),
        }
    }
}

impl MobilityMinutes {
    pub fn add(&mut self, position: Position, sets: u8, seconds_per_set: u8) {
        let minutes = f64::from(sets) * f64::from(seconds_per_set) / 60.0;
        *self.positions.entry(position).or_default() += minutes;
        for &muscle in position.muscles() {
            *self.muscles.entry(muscle).or_default() += minutes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_count_for_each_stretched_muscle() {
        let mut minutes = MobilityMinutes::default();
        minutes.add(Position::DeepSquat, 2, 60);
        minutes.add(Position::HipsApart, 3, 32);

        assert_eq!(minutes.positions[&Position::DeepSquat], 2.0);
        assert_eq!(minutes.positions[&Position::Ankles], 0.0);
        assert_eq!(minutes.muscles[&Muscle::Glutes], 2.0);
        assert!((minutes.muscles[&Muscle::Adductors] - 3.6).abs() < 1e-9);
        assert_eq!(minutes.muscles.len(), Muscle::ALL.len());
    }

    #[test]
    fn slow_reps_take_four_seconds_each() {
        let loaded = drill(Position::Hamstrings, Step::Loaded);
        assert_eq!((loaded.reps, loaded.seconds_per_set), (Some(8), 32));
        let hold = drill(Position::DeepSquat, Step::Loaded);
        assert_eq!((hold.reps, hold.seconds_per_set), (None, 60));
    }
}
