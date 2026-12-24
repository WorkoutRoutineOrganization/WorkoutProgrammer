//! Prilepin's table, and the set and rep schemes chosen from it.
//!
//! | % of 1RM | Reps per set | Total reps | Optimal total |
//! |----------|--------------|------------|---------------|
//! | 55-65    | 3-6          | 18-30      | 24            |
//! | 70-80    | 3-6          | 12-24      | 18            |
//! | 80-90    | 2-4          | 10-20      | 15            |
//! | 90+      | 1-2          | 4-10       | 7             |
//!
//! The totals apply to one exercise in one workout.
//! Source: <https://torokhtiy.com/blogs/guides/prilepins-chart>

use serde::{Deserialize, Serialize};

use crate::rep_range::RepRange;

/// Which row of the table the week uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Intensity {
    Light,
    Moderate,
    Heavy,
    Max,
}

/// Where in the row's total rep range the week lands: its minimum, its optimal
/// total, or its maximum.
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
    pub sets: u8,
    pub reps: u8,
    /// `None` when the exercise is outside Prilepin's table. The weight is then
    /// chosen by effort: one that leaves one to three reps in reserve.
    pub percent_of_one_rep_max: Option<u8>,
}

/// The most sets given for one exercise in one workout.
const MAX_SETS: u8 = 10;

/// Chooses the work for an exercise from the week's settings and the exercise's
/// suggested rep range.
///
/// Prilepin's table sets the percentage and total reps, and the rep range limits
/// the reps in each set. An exercise whose range starts above what the table
/// allows per set can't follow it: 8 reps at 85%, for example, is more than most
/// people can do. Those exercises use [`within_range`] instead.
///
/// Without a rep range, the table is used as it is.
pub fn prescribe(
    intensity: Intensity,
    volume: Volume,
    rep_range: Option<RepRange>,
) -> Prescription {
    let scheme = table_scheme(intensity, volume);
    let Some(range) = rep_range else {
        return scheme;
    };
    if range.min() > max_reps_per_set(intensity) {
        return within_range(intensity, volume, range);
    }
    let reps = scheme.reps.clamp(range.min(), range.max());
    let total_reps = scheme.sets * scheme.reps;
    Prescription {
        sets: total_reps.div_ceil(reps).min(MAX_SETS),
        reps,
        ..scheme
    }
}

/// The scheme for exercises that don't fit Prilepin's table: intensity picks the
/// reps, from the top of the range in a light week to the bottom in a max week,
/// and volume picks the sets. Both are this project's choice.
fn within_range(intensity: Intensity, volume: Volume, range: RepRange) -> Prescription {
    let width = u16::from(range.max() - range.min());
    let thirds_from_bottom = match intensity {
        Intensity::Light => 3,
        Intensity::Moderate => 2,
        Intensity::Heavy => 1,
        Intensity::Max => 0,
    };
    Prescription {
        sets: match volume {
            Volume::Low => 2,
            Volume::Medium => 3,
            Volume::High => 4,
        },
        reps: range.min() + (width * thirds_from_bottom / 3) as u8,
        percent_of_one_rep_max: None,
    }
}

/// The top of the table's reps per set for a row.
fn max_reps_per_set(intensity: Intensity) -> u8 {
    match intensity {
        Intensity::Light | Intensity::Moderate => 6,
        Intensity::Heavy => 4,
        Intensity::Max => 2,
    }
}

/// Looks up the table's scheme for a week's settings.
///
/// The table gives ranges, not schemes, so several set and rep splits can reach
/// the same total. The splits here are this project's choice: they keep most
/// workouts to four to seven sets. Heavy with high volume is the exception,
/// because sets of four at 85% leave little in reserve.
fn table_scheme(intensity: Intensity, volume: Volume) -> Prescription {
    // The middle of each row's range. The top row has no upper limit, so it
    // uses the bottom.
    let percent_of_one_rep_max = match intensity {
        Intensity::Light => 60,
        Intensity::Moderate => 75,
        Intensity::Heavy => 85,
        Intensity::Max => 90,
    };
    let (sets, reps) = match (intensity, volume) {
        (Intensity::Light, Volume::Low) => (6, 3),
        (Intensity::Light, Volume::Medium) => (6, 4),
        (Intensity::Light, Volume::High) => (6, 5),
        (Intensity::Moderate, Volume::Low) => (4, 3),
        (Intensity::Moderate, Volume::Medium) => (6, 3),
        (Intensity::Moderate, Volume::High) => (6, 4),
        (Intensity::Heavy, Volume::Low) => (5, 2),
        (Intensity::Heavy, Volume::Medium) => (5, 3),
        (Intensity::Heavy, Volume::High) => (10, 2),
        (Intensity::Max, Volume::Low) => (4, 1),
        (Intensity::Max, Volume::Medium) => (7, 1),
        (Intensity::Max, Volume::High) => (5, 2),
    };
    Prescription {
        sets,
        reps,
        percent_of_one_rep_max: Some(percent_of_one_rep_max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scheme_matches_prilepins_table() {
        // (row, % range, reps per set, [minimum, optimal, maximum] total reps)
        let table = [
            (Intensity::Light, 55..=65, 3..=6, [18, 24, 30]),
            (Intensity::Moderate, 70..=80, 3..=6, [12, 18, 24]),
            (Intensity::Heavy, 80..=90, 2..=4, [10, 15, 20]),
            (Intensity::Max, 90..=100, 1..=2, [4, 7, 10]),
        ];
        for (intensity, percents, reps, totals) in table {
            for (volume, total) in [Volume::Low, Volume::Medium, Volume::High]
                .into_iter()
                .zip(totals)
            {
                let scheme = prescribe(intensity, volume, None);
                let context = format!("{intensity:?} {volume:?}: {scheme:?}");
                assert_eq!(scheme.sets * scheme.reps, total, "{context}");
                assert!(reps.contains(&scheme.reps), "{context}");
                assert!(
                    percents.contains(&scheme.percent_of_one_rep_max.unwrap()),
                    "{context}"
                );
            }
        }
    }

    const INTENSITIES: [Intensity; 4] = [
        Intensity::Light,
        Intensity::Moderate,
        Intensity::Heavy,
        Intensity::Max,
    ];
    const VOLUMES: [Volume; 3] = [Volume::Low, Volume::Medium, Volume::High];

    fn range(min: u8, max: u8) -> Option<RepRange> {
        Some(RepRange::new(min, max).unwrap())
    }

    #[test]
    fn low_rep_exercises_keep_the_tables_total_with_more_sets() {
        for intensity in INTENSITIES {
            for volume in VOLUMES {
                let table = prescribe(intensity, volume, None);
                let snatch = prescribe(intensity, volume, range(1, 3));
                assert!(snatch.reps <= 3);
                assert_eq!(snatch.sets * snatch.reps, table.sets * table.reps);
                assert_eq!(snatch.percent_of_one_rep_max, table.percent_of_one_rep_max);
            }
        }
        let light = prescribe(Intensity::Light, Volume::High, range(1, 3));
        assert_eq!((light.sets, light.reps), (10, 3));
    }

    #[test]
    fn a_wide_range_leaves_the_table_unchanged() {
        for intensity in INTENSITIES {
            for volume in VOLUMES {
                assert_eq!(
                    prescribe(intensity, volume, range(1, 12)),
                    prescribe(intensity, volume, None)
                );
            }
        }
    }

    #[test]
    fn high_rep_exercises_use_their_own_range() {
        let schemes = INTENSITIES.map(|intensity| {
            let scheme = prescribe(intensity, Volume::Medium, range(8, 20));
            (scheme.sets, scheme.reps, scheme.percent_of_one_rep_max)
        });
        assert_eq!(
            schemes,
            [(3, 20, None), (3, 16, None), (3, 12, None), (3, 8, None)]
        );
    }

    #[test]
    fn every_range_gives_a_usable_scheme() {
        for min in 1..=100 {
            for max in min..=100 {
                for intensity in INTENSITIES {
                    for volume in VOLUMES {
                        let scheme = prescribe(intensity, volume, range(min, max));
                        let context = format!("{min}-{max} {intensity:?} {volume:?}: {scheme:?}");
                        assert!((min..=max).contains(&scheme.reps), "{context}");
                        assert!((1..=MAX_SETS).contains(&scheme.sets), "{context}");
                        if scheme.percent_of_one_rep_max.is_some() {
                            assert!(scheme.reps <= max_reps_per_set(intensity), "{context}");
                        }
                    }
                }
            }
        }
    }
}
