//! Top sets: one heavy set before an exercise's other sets, which then become
//! its lighter backoff sets.

use serde::Serialize;

use crate::intensity::{Intensity, Prescription, Volume, hardest_percent};
use crate::rep_range::RepRange;

/// The most reps in a top set.
pub const MAX_TOP_SET_REPS: u8 = 5;

/// How hard a top set should feel, from 1 to 10. Ten means no more reps were
/// possible, and each point below it is one rep left.
const TARGET_RPE: u8 = 8;

/// The most a backoff set can weigh, as a share of the top set.
const MAX_BACKOFF_SHARE: f64 = 0.95;

/// One set, as heavy as `rpe` allows on the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TopSet {
    pub reps: u8,
    pub rpe: u8,
    /// What a set this hard usually weighs. The RPE decides the real weight.
    pub percent_of_one_rep_max: u8,
}

/// The reps for a week's top sets when the user didn't choose them: singles in
/// heavy weeks, fives in high-volume weeks, and triples in the rest.
fn usual_reps(intensity: Intensity, volume: Volume) -> u8 {
    match (intensity, volume) {
        (Intensity::Max | Intensity::HeavyPlus | Intensity::Heavy, _) => 1,
        (_, Volume::High) => 5,
        (_, Volume::Low | Volume::Medium) => 3,
    }
}

/// Whether any top set is within the exercise's suggested reps.
pub(crate) fn suits(rep_range: RepRange) -> bool {
    rep_range.min() <= MAX_TOP_SET_REPS
}

/// Puts a top set in place of one of the sets in `work`, and keeps at least one
/// backoff set. The reps are moved into `rep_range`, which must suit top sets.
///
/// Backoff sets keep the week's percentage, unless that is too close to the top
/// set. Max weeks have no top set, because all their sets are already singles
/// heavier than one.
pub(crate) fn add_top_set(
    work: Prescription,
    intensity: Intensity,
    volume: Volume,
    rep_range: Option<RepRange>,
    chosen_reps: Option<u8>,
) -> Prescription {
    if intensity == Intensity::Max {
        return work;
    }
    let mut reps = chosen_reps.unwrap_or_else(|| usual_reps(intensity, volume));
    if let Some(range) = rep_range {
        reps = reps.clamp(range.min(), range.max());
    }
    let reps_left = 10 - TARGET_RPE;
    let percent = hardest_percent(reps + reps_left).round();
    let max_backoff_percent = (percent * MAX_BACKOFF_SHARE).round() as u8;
    Prescription {
        top_set: Some(TopSet {
            reps,
            rpe: TARGET_RPE,
            percent_of_one_rep_max: percent as u8,
        }),
        sets: work.sets.saturating_sub(1).max(1),
        percent_of_one_rep_max: work
            .percent_of_one_rep_max
            .map(|percent| percent.min(max_backoff_percent)),
        ..work
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intensity::prescribe;

    const VOLUMES: [Volume; 3] = [Volume::Low, Volume::Medium, Volume::High];

    fn range(min: u8, max: u8) -> Option<RepRange> {
        Some(RepRange::new(min, max).unwrap())
    }

    fn with_top_set(
        intensity: Intensity,
        volume: Volume,
        rep_range: Option<RepRange>,
        chosen_reps: Option<u8>,
    ) -> Prescription {
        let work = prescribe(intensity, volume, rep_range, None);
        add_top_set(work, intensity, volume, rep_range, chosen_reps)
    }

    #[test]
    fn heavy_weeks_get_singles_and_high_volume_weeks_get_fives() {
        let reps = |intensity| {
            VOLUMES.map(|volume| {
                let work = with_top_set(intensity, volume, None, None);
                work.top_set.unwrap().reps
            })
        };
        assert_eq!(reps(Intensity::HeavyPlus), [1, 1, 1]);
        assert_eq!(reps(Intensity::Heavy), [1, 1, 1]);
        for intensity in [
            Intensity::ModeratePlus,
            Intensity::Moderate,
            Intensity::LightPlus,
            Intensity::Light,
        ] {
            assert_eq!(reps(intensity), [3, 3, 5]);
        }
    }

    #[test]
    fn a_top_set_replaces_one_of_the_weeks_sets() {
        let work = with_top_set(Intensity::Heavy, Volume::Medium, None, None);
        let top_set = TopSet {
            reps: 1,
            rpe: 8,
            percent_of_one_rep_max: 93,
        };
        assert_eq!(work.top_set, Some(top_set));
        assert_eq!(
            (work.sets, work.reps, work.percent_of_one_rep_max),
            (4, Some(3), Some(84))
        );

        // Long sets have no percentage to change.
        let work = with_top_set(Intensity::Moderate, Volume::High, range(1, 12), None);
        assert_eq!(work.top_set.unwrap().reps, 5);
        assert_eq!((work.sets, work.flexible_reps), (3, range(8, 12)));
        assert_eq!(work.percent_of_one_rep_max, None);
    }

    #[test]
    fn a_single_set_stays_as_a_backoff_set() {
        let work = prescribe(Intensity::HeavyPlus, Volume::Low, None, Some(12));
        assert_eq!(work.sets, 1);
        let work = add_top_set(work, Intensity::HeavyPlus, Volume::Low, None, None);
        assert_eq!((work.sets, work.reps), (1, Some(12)));
    }

    #[test]
    fn top_sets_stay_within_the_exercises_reps() {
        let reps = |rep_range, chosen_reps| {
            let work = with_top_set(Intensity::Light, Volume::High, rep_range, chosen_reps);
            work.top_set.unwrap().reps
        };
        assert_eq!(reps(range(1, 3), None), 3);
        assert_eq!(reps(range(4, 8), Some(1)), 4);
        assert_eq!(reps(range(1, 12), Some(2)), 2);
        assert!(suits(RepRange::new(5, 8).unwrap()));
        assert!(!suits(RepRange::new(6, 8).unwrap()));
    }

    #[test]
    fn backoff_sets_are_always_lighter() {
        for intensity in Intensity::ALL {
            for volume in VOLUMES {
                for reps in 1..=MAX_TOP_SET_REPS {
                    let work = with_top_set(intensity, volume, None, Some(reps));
                    let Some(top_set) = work.top_set else {
                        assert_eq!(intensity, Intensity::Max);
                        continue;
                    };
                    let backoff = f64::from(work.percent_of_one_rep_max.unwrap());
                    let top = f64::from(top_set.percent_of_one_rep_max);
                    assert!(backoff <= (top * 0.95).round(), "{intensity:?}: {work:?}");
                }
            }
        }
    }

    #[test]
    fn max_weeks_have_no_top_set() {
        for volume in VOLUMES {
            assert_eq!(
                with_top_set(Intensity::Max, volume, None, Some(5)),
                prescribe(Intensity::Max, volume, None, None)
            );
        }
    }
}
