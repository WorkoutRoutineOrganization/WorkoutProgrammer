//! The intensity levels, and how the work for an exercise is chosen from them.

use serde::{Deserialize, Serialize};

use crate::goal::{Goal, KnownExercise};
use crate::rep_range::RepRange;
use crate::top_set::TopSet;

/// How heavy a week is, from heaviest to lightest. The "plus" levels are the
/// heavier half of their pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intensity {
    Max,
    HeavyPlus,
    Heavy,
    ModeratePlus,
    Moderate,
    LightPlus,
    Light,
}

/// Where in the level's total rep range the week lands: its minimum, its middle,
/// or its maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Volume {
    Low,
    Medium,
    High,
}

/// The work to do for one exercise in one workout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Prescription {
    /// The heavy set to do first, if the exercise has one. The rest of the work is
    /// then its backoff sets.
    pub top_set: Option<TopSet>,
    pub sets: u8,
    /// `None` when `flexible_reps` is given instead.
    pub reps: Option<u8>,
    /// For sets that build muscle, where the exact reps don't matter. Any number
    /// in the range will do, with a weight that leaves one to three in reserve.
    pub flexible_reps: Option<RepRange>,
    /// `None` when `flexible_reps` is given.
    pub percent_of_one_rep_max: Option<u8>,
}

/// A polynomial, with the constant term first.
struct Polynomial(&'static [f64]);

impl Polynomial {
    fn at(&self, x: f64) -> f64 {
        self.0.iter().rev().fold(0.0, |sum, term| sum * x + term)
    }
}

/// What a level asks for from one exercise in one workout.
struct IntensitySetting {
    /// The percentage of the 1RM for a number of reps per set.
    ///
    /// Every curve but Max is fitted to a chart that covers 1 to 10 reps, and
    /// falls too fast past that: Moderate and Light are below zero at 20.
    percent_for_reps: Polynomial,
    min_optimal_reps: u8,
    max_optimal_reps: u8,
    min_total_reps: u8,
    max_total_reps: u8,
}

const MAX: IntensitySetting = IntensitySetting {
    percent_for_reps: Polynomial(&[100.0, -2.48, 0.0307, -0.000249, 0.00000125]),
    min_optimal_reps: 1,
    max_optimal_reps: 1,
    min_total_reps: 4,
    max_total_reps: 10,
};

const HEAVY_PLUS: IntensitySetting = IntensitySetting {
    percent_for_reps: Polynomial(&[97.711, -3.411, 0.1003, -0.0049]),
    min_optimal_reps: 1,
    max_optimal_reps: 2,
    min_total_reps: 4,
    max_total_reps: 10,
};

const HEAVY: IntensitySetting = IntensitySetting {
    percent_for_reps: Polynomial(&[92.825, -3.4844, 0.1733, -0.01]),
    min_optimal_reps: 2,
    max_optimal_reps: 4,
    min_total_reps: 10,
    max_total_reps: 20,
};

const MODERATE_PLUS: IntensitySetting = IntensitySetting {
    percent_for_reps: Polynomial(&[82.753, -3.2897, 0.2095, -0.0124]),
    min_optimal_reps: 3,
    max_optimal_reps: 6,
    min_total_reps: 12,
    max_total_reps: 24,
};

const MODERATE: IntensitySetting = IntensitySetting {
    percent_for_reps: Polynomial(&[77.707, -3.1739, 0.2206, -0.013]),
    min_optimal_reps: 3,
    max_optimal_reps: 6,
    min_total_reps: 12,
    max_total_reps: 24,
};

/// The original curve was fitted to the chart's 80% row, like
/// [`MODERATE_PLUS`], which made this level heavier than [`MODERATE`]. This one
/// is fitted to the 72.5% row, the only one between Moderate and Light.
const LIGHT_PLUS: IntensitySetting = IntensitySetting {
    percent_for_reps: Polynomial(&[75.1507, -3.1028, 0.2278, -0.0136]),
    min_optimal_reps: 3,
    max_optimal_reps: 6,
    min_total_reps: 18,
    max_total_reps: 30,
};

const LIGHT: IntensitySetting = IntensitySetting {
    percent_for_reps: Polynomial(&[72.67, -3.0766, 0.2387, -0.0143]),
    min_optimal_reps: 3,
    max_optimal_reps: 6,
    min_total_reps: 18,
    max_total_reps: 30,
};

impl Intensity {
    /// Every level, from heaviest to lightest.
    pub const ALL: [Self; 7] = [
        Self::Max,
        Self::HeavyPlus,
        Self::Heavy,
        Self::ModeratePlus,
        Self::Moderate,
        Self::LightPlus,
        Self::Light,
    ];

    /// Whether the level is Moderate+ or lighter. High volume then means longer sets
    /// where the exercise allows them, and competition lifts get fewer sets.
    fn is_moderate_or_light(self) -> bool {
        match self {
            Self::Max | Self::HeavyPlus | Self::Heavy => false,
            Self::ModeratePlus | Self::Moderate | Self::LightPlus | Self::Light => true,
        }
    }

    fn setting(self) -> &'static IntensitySetting {
        match self {
            Self::Max => &MAX,
            Self::HeavyPlus => &HEAVY_PLUS,
            Self::Heavy => &HEAVY,
            Self::ModeratePlus => &MODERATE_PLUS,
            Self::Moderate => &MODERATE,
            Self::LightPlus => &LIGHT_PLUS,
            Self::Light => &LIGHT,
        }
    }
}

impl IntensitySetting {
    fn total_reps(&self, volume: Volume) -> u8 {
        match volume {
            Volume::Low => self.min_total_reps,
            Volume::Medium => (self.min_total_reps + self.max_total_reps) / 2,
            Volume::High => self.max_total_reps,
        }
    }
}

/// Sets get more reps before an exercise gets more sets than this.
const PREFERRED_SETS: u8 = 6;

/// The most sets given for one exercise in one workout.
const MAX_SETS: u8 = 10;

/// The most reps per set that get a percentage. The curves are fitted to 1 to 10
/// reps, and are close enough at 11 and 12.
pub const MAX_CHOSEN_REPS: u8 = 12;

/// The most a person can usually lift for a number of reps, as a percentage of the
/// 1RM.
pub(crate) fn hardest_percent(reps: u8) -> f64 {
    hardest_percent_at(f64::from(reps))
}

/// [`hardest_percent`] between whole reps, because RPE goes in half steps.
pub(crate) fn hardest_percent_at(reps: f64) -> f64 {
    MAX.percent_for_reps.at(reps)
}

/// The most reps a person can usually do at a percentage of the 1RM, up to 30.
pub(crate) fn most_reps(percent: u8) -> u8 {
    (1..=30)
        .take_while(|&reps| hardest_percent(reps).round() >= f64::from(percent))
        .last()
        .unwrap_or(1)
}

/// Chooses the work for an exercise from the week's settings, its goal and suggested
/// rep range if it is a known exercise, and the reps per set the user chose for it, if any.
///
/// Volume sets the total reps. Chosen reps are used as they are. Otherwise, the
/// sets are as short as the level and the rep range allow, unless that takes more
/// than [`PREFERRED_SETS`] sets. The level's curve then gives the percentage for
/// that many reps.
///
/// Competition lifts get [`competition_sets`] in weeks that aren't heavy. Their sets
/// are too short to reach the total reps without a lot of them.
///
/// Max ignores chosen reps, because its curve is close to the most a person can
/// lift for each number of reps, which can't be repeated for several sets.
///
/// Two kinds of work use [`by_effort`] instead: exercises whose range starts above
/// the level's optimal reps, and long sets of exercises like squats, which are for
/// building muscle in high-volume weeks that aren't heavy. For unknown exercises, only
/// the level limits the reps.
pub fn prescribe(
    intensity: Intensity,
    volume: Volume,
    exercise: Option<KnownExercise>,
    chosen_reps: Option<u8>,
) -> Prescription {
    let setting = intensity.setting();
    let total_reps = setting.total_reps(volume);
    let chosen_reps = chosen_reps.filter(|_| intensity != Intensity::Max);
    let reps = if let Some(reps) = chosen_reps {
        reps
    } else {
        let (mut min_reps, mut max_reps) = (setting.min_optimal_reps, setting.max_optimal_reps);
        if let Some(KnownExercise {
            rep_range: range, ..
        }) = exercise
        {
            if range.min() > max_reps {
                return by_effort(volume, range);
            }
            if volume == Volume::High
                && intensity.is_moderate_or_light()
                && let Some(long_sets) = range.long_sets()
            {
                return by_effort(volume, long_sets);
            }
            max_reps = max_reps.min(range.max());
            min_reps = min_reps.max(range.min()).min(max_reps);
        }
        total_reps
            .div_ceil(PREFERRED_SETS)
            .clamp(min_reps, max_reps)
    };
    let is_competition = exercise.is_some_and(|known| known.goal == Goal::Competition);
    let wanted_sets = if is_competition && intensity.is_moderate_or_light() {
        competition_sets(volume)
    } else {
        // Round up to reach the total.
        total_reps.div_ceil(reps)
    };
    // Stay within the level's maximum, except that one set of the chosen reps can
    // be more than that.
    let sets = wanted_sets
        .min(setting.max_total_reps / reps)
        .clamp(1, MAX_SETS);
    Prescription {
        top_set: None,
        sets,
        reps: Some(reps),
        flexible_reps: None,
        percent_of_one_rep_max: Some(setting.percent_for_reps.at(f64::from(reps)).round() as u8),
    }
}

/// The sets of a competition lift in weeks that aren't heavy. These weeks are for
/// building a base or for recovery, so they don't need many sets. The numbers are
/// this project's choice.
fn competition_sets(volume: Volume) -> u8 {
    match volume {
        Volume::Low => 4,
        Volume::Medium => 5,
        Volume::High => 6,
    }
}

/// The fewest reps in a set that trains strength endurance.
pub(crate) const MIN_ENDURANCE_REPS: u8 = 15;

/// The most reps in strength endurance sets of an exercise that isn't in the list.
const USUAL_MAX_ENDURANCE_REPS: u8 = 20;

/// The reps for strength endurance sets of an exercise with these suggested reps, or
/// `None` if they are too few.
pub(crate) fn endurance_reps(suggested: Option<RepRange>) -> Option<RepRange> {
    let (min, max) = suggested.map_or((1, USUAL_MAX_ENDURANCE_REPS), |range| {
        (range.min(), range.max())
    });
    RepRange::new(min.max(MIN_ENDURANCE_REPS), max).ok()
}

/// Chooses strength endurance sets, which are long and leave few reps in reserve. As
/// the curves don't reach that many reps, they have no percentage, and only the volume
/// changes them from week to week.
pub(crate) fn prescribe_endurance(volume: Volume, reps: RepRange) -> Prescription {
    by_effort(volume, reps)
}

/// Work where any reps in the range will do. Volume sets the number of sets, and
/// how many is this project's choice.
fn by_effort(volume: Volume, reps: RepRange) -> Prescription {
    Prescription {
        top_set: None,
        sets: match volume {
            Volume::Low => 2,
            Volume::Medium => 3,
            Volume::High => 4,
        },
        reps: None,
        flexible_reps: Some(reps),
        percent_of_one_rep_max: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOLUMES: [Volume; 3] = [Volume::Low, Volume::Medium, Volume::High];

    fn range(min: u8, max: u8) -> Option<RepRange> {
        Some(RepRange::new(min, max).unwrap())
    }

    fn known(goal: Goal, min: u8, max: u8) -> Option<KnownExercise> {
        range(min, max).map(|rep_range| KnownExercise { goal, rep_range })
    }

    /// An exercise whose goal has no rules of its own.
    fn strength(min: u8, max: u8) -> Option<KnownExercise> {
        known(Goal::GeneralStrength, min, max)
    }

    fn described(work: Prescription) -> (u8, u8, u8) {
        (
            work.sets,
            work.reps.unwrap(),
            work.percent_of_one_rep_max.unwrap(),
        )
    }

    /// Sets, reps and percentage for low, medium and high volume.
    fn schemes(intensity: Intensity, exercise: Option<KnownExercise>) -> [(u8, u8, u8); 3] {
        VOLUMES.map(|volume| {
            let work = prescribe(intensity, volume, exercise, None);
            described(work)
        })
    }

    #[test]
    fn curves_follow_the_chart_they_were_fitted_to() {
        let reps = [1, 2, 3, 4, 5, 6, 8, 10];
        let chart = [
            (
                Intensity::HeavyPlus,
                [95.0, 90.3, 88.0, 85.5, 83.3, 80.0, 73.6, 69.0],
            ),
            (
                Intensity::Heavy,
                [90.0, 85.7, 83.5, 81.0, 79.1, 76.3, 70.2, 65.5],
            ),
            (
                Intensity::ModeratePlus,
                [80.0, 76.3, 74.5, 72.0, 70.7, 67.7, 63.2, 58.5],
            ),
            (
                Intensity::Moderate,
                [75.0, 71.6, 70.0, 67.5, 66.5, 63.3, 59.7, 55.0],
            ),
            (
                Intensity::LightPlus,
                [72.5, 69.2, 67.8, 65.3, 64.4, 61.2, 58.0, 53.3],
            ),
            (
                Intensity::Light,
                [70.0, 66.9, 65.5, 63.0, 62.3, 59.0, 56.2, 51.5],
            ),
        ];
        for (intensity, percents) in chart {
            for (reps, percent) in reps.into_iter().zip(percents) {
                let curve = intensity.setting().percent_for_reps.at(f64::from(reps));
                assert!((curve - percent).abs() < 1.0, "{intensity:?} at {reps}");
            }
        }
    }

    #[test]
    fn each_level_is_lighter_than_the_one_before() {
        for reps in 1..=10 {
            let percents =
                Intensity::ALL.map(|level| level.setting().percent_for_reps.at(f64::from(reps)));
            assert!(percents.is_sorted_by(|a, b| a > b), "{reps}: {percents:?}");
        }
    }

    #[test]
    fn each_level_has_its_own_schemes() {
        let expected = [
            (Intensity::Max, [(4, 1, 98), (7, 1, 98), (10, 1, 98)]),
            (Intensity::HeavyPlus, [(4, 1, 94), (4, 2, 91), (5, 2, 91)]),
            (Intensity::Heavy, [(5, 2, 86), (5, 3, 84), (5, 4, 81)]),
            (
                Intensity::ModeratePlus,
                [(4, 3, 74), (6, 3, 74), (6, 4, 72)],
            ),
            (Intensity::Moderate, [(4, 3, 70), (6, 3, 70), (6, 4, 68)]),
            (Intensity::LightPlus, [(6, 3, 68), (6, 4, 66), (6, 5, 64)]),
            (Intensity::Light, [(6, 3, 65), (6, 4, 63), (6, 5, 61)]),
        ];
        for (intensity, expected) in expected {
            assert_eq!(schemes(intensity, None), expected, "{intensity:?}");
            // A range wider than the level's changes nothing.
            assert_eq!(
                schemes(intensity, strength(1, 9)),
                expected,
                "{intensity:?}"
            );
        }
    }

    #[test]
    fn low_rep_exercises_get_more_sets_and_the_weight_for_their_reps() {
        assert_eq!(
            schemes(Intensity::Light, strength(1, 3)),
            [(6, 3, 65), (8, 3, 65), (10, 3, 65)]
        );
        // Seven sets of three would be over the level's 20 reps.
        assert_eq!(schemes(Intensity::Heavy, strength(1, 3))[2], (6, 3, 84));
    }

    #[test]
    fn competition_lifts_get_fewer_sets_in_weeks_that_are_not_heavy() {
        let snatch = known(Goal::Competition, 1, 3);
        for intensity in Intensity::ALL {
            if !intensity.is_moderate_or_light() {
                assert_eq!(
                    schemes(intensity, snatch),
                    schemes(intensity, strength(1, 3))
                );
                continue;
            }
            assert_eq!(schemes(intensity, snatch).map(|work| work.0), [4, 5, 6]);
            for reps in 1..=3 {
                let work = VOLUMES
                    .map(|volume| described(prescribe(intensity, volume, snatch, Some(reps))));
                assert_eq!(
                    work.map(|work| (work.0, work.1)),
                    [(4, reps), (5, reps), (6, reps)]
                );
            }
        }
        assert_eq!(
            schemes(Intensity::Light, snatch),
            [(4, 3, 65), (5, 3, 65), (6, 3, 65)]
        );
    }

    #[test]
    fn high_rep_exercises_only_get_sets() {
        for intensity in Intensity::ALL {
            let work = prescribe(intensity, Volume::Medium, strength(8, 20), None);
            assert_eq!(
                (
                    work.sets,
                    work.reps,
                    work.flexible_reps,
                    work.percent_of_one_rep_max
                ),
                (3, None, range(8, 20), None)
            );
        }
    }

    #[test]
    fn squats_get_long_sets_in_high_volume_weeks_that_are_not_heavy() {
        for intensity in Intensity::ALL {
            for volume in VOLUMES {
                let work = prescribe(intensity, volume, strength(1, 12), None);
                if volume == Volume::High && intensity.is_moderate_or_light() {
                    assert_eq!((work.sets, work.flexible_reps), (4, range(8, 12)));
                } else {
                    assert_eq!(work, prescribe(intensity, volume, None, None));
                }
            }
        }
    }

    #[test]
    fn chosen_reps_get_the_weight_for_them() {
        let squat = |intensity, volume, reps| {
            described(prescribe(intensity, volume, strength(1, 12), Some(reps)))
        };
        assert_eq!(squat(Intensity::Light, Volume::High, 10), (3, 10, 51));
        assert_eq!(squat(Intensity::Moderate, Volume::Medium, 8), (3, 8, 60));
        assert_eq!(squat(Intensity::Heavy, Volume::Medium, 8), (2, 8, 71));
        assert_eq!(squat(Intensity::HeavyPlus, Volume::Low, 12), (1, 12, 63));
        // Max stays at singles.
        assert_eq!(squat(Intensity::Max, Volume::Low, 12), (4, 1, 98));
    }

    #[test]
    fn every_chosen_rep_count_gives_usable_work() {
        for intensity in Intensity::ALL {
            let setting = intensity.setting();
            for volume in VOLUMES {
                for reps in 1..=MAX_CHOSEN_REPS {
                    let work = prescribe(intensity, volume, None, Some(reps));
                    let (sets, reps, percent) = described(work);
                    let context = format!("{intensity:?} {volume:?}: {work:?}");
                    assert!((1..=MAX_SETS).contains(&sets), "{context}");
                    assert!(
                        sets == 1 || sets * reps <= setting.max_total_reps,
                        "{context}"
                    );
                    assert!((45..=98).contains(&percent), "{context}");
                }
            }
        }
    }

    #[test]
    fn every_range_gives_usable_work() {
        for min in 1..=100 {
            for max in min..=100 {
                for (intensity, goal) in Intensity::ALL
                    .into_iter()
                    .flat_map(|intensity| Goal::ALL.map(|goal| (intensity, goal)))
                {
                    let setting = intensity.setting();
                    for volume in VOLUMES {
                        let work = prescribe(intensity, volume, known(goal, min, max), None);
                        let context =
                            format!("{goal:?} {min}-{max} {intensity:?} {volume:?}: {work:?}");
                        assert!((1..=MAX_SETS).contains(&work.sets), "{context}");
                        assert_eq!(work.reps.is_some(), work.percent_of_one_rep_max.is_some());
                        assert_eq!(work.reps.is_none(), work.flexible_reps.is_some());
                        if let Some(reps) = work.flexible_reps {
                            assert!(min <= reps.min() && reps.max() <= max, "{context}");
                        }
                        if let Some(reps) = work.reps {
                            assert!((min..=max).contains(&reps), "{context}");
                            assert!(reps <= setting.max_optimal_reps, "{context}");
                            assert!(work.sets * reps <= setting.max_total_reps, "{context}");
                        }
                    }
                }
            }
        }
    }
}
