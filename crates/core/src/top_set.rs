//! Top sets: one heavy set before an exercise's other sets, which then become
//! its lighter backoff sets.

use serde::Serialize;

use crate::intensity::{Intensity, MAX_CHOSEN_REPS, Prescription, Volume, hardest_percent};
use crate::rep_range::RepRange;

/// The most reps in a top set.
pub const MAX_TOP_SET_REPS: u8 = 5;

/// How many more reps should be possible after a top set. Its RPE is ten minus this.
const REPS_LEFT: u8 = 2;

/// How much lighter than the top set backoff sets are at least, in percent.
const MIN_BACKOFF_DROP: f64 = 5.0;

/// One set, as heavy as `rpe` allows on the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TopSet {
    pub reps: u8,
    pub rpe: u8,
    /// What a set this hard usually weighs. The RPE decides the real weight.
    pub percent_of_one_rep_max: u8,
    /// How much lighter than the weight actually lifted the backoff sets are, in
    /// percent. `None` when they are too long to say.
    pub backoff_drop_percent: Option<u8>,
}

/// The reps for a week's top sets when the user didn't choose them: singles in
/// heavy weeks, and fives or triples in moderate weeks. Light weeks have no top
/// set, so that they stay easy.
fn usual_reps(intensity: Intensity, volume: Volume) -> Option<u8> {
    match (intensity, volume) {
        (Intensity::Max | Intensity::HeavyPlus | Intensity::Heavy, _) => Some(1),
        (Intensity::ModeratePlus | Intensity::Moderate, Volume::High) => Some(5),
        (Intensity::ModeratePlus | Intensity::Moderate, _) => Some(3),
        (Intensity::LightPlus | Intensity::Light, _) => None,
    }
}

/// Whether any top set is within the exercise's suggested reps.
pub(crate) fn suits(rep_range: RepRange) -> bool {
    rep_range.min() <= MAX_TOP_SET_REPS
}

/// Puts a top set before the sets in `work`, which become its backoff sets. The
/// reps are moved into `rep_range`, which must suit top sets.
///
/// The top set's reps count toward the exercise's total, so longer top sets leave
/// fewer backoff sets, but at least one. Light weeks only have a top set when its
/// reps are chosen. Max weeks never do, because all their sets are already singles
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
    let Some(mut reps) = chosen_reps.or_else(|| usual_reps(intensity, volume)) else {
        return work;
    };
    if let Some(range) = rep_range {
        reps = reps.clamp(range.min(), range.max());
    }
    let percent = hardest_percent(reps + REPS_LEFT).round();
    let backoff_drop = backoff_percent(&work).map(|backoff| {
        (100.0 * (1.0 - backoff / percent))
            .round()
            .max(MIN_BACKOFF_DROP)
    });

    let backoff_reps = work
        .reps
        .or(work.flexible_reps.map(RepRange::min))
        .unwrap_or(1);
    let total_reps = u16::from(work.sets) * u16::from(backoff_reps);
    let sets = total_reps.saturating_sub(u16::from(reps)) / u16::from(backoff_reps);

    Prescription {
        top_set: Some(TopSet {
            reps,
            rpe: 10 - REPS_LEFT,
            percent_of_one_rep_max: percent as u8,
            backoff_drop_percent: backoff_drop.map(|drop| drop as u8),
        }),
        sets: sets.max(1) as u8,
        percent_of_one_rep_max: work
            .percent_of_one_rep_max
            .and(backoff_drop)
            .map(|drop| (percent * (1.0 - drop / 100.0)).round() as u8),
        ..work
    }
}

/// What the backoff sets should weigh, as a percentage of the 1RM.
///
/// Flexible sets have no percentage of their own, so theirs is what usually leaves
/// [`REPS_LEFT`] at the middle of the range. That is `None` for sets too long for
/// a percentage.
fn backoff_percent(work: &Prescription) -> Option<f64> {
    if let Some(percent) = work.percent_of_one_rep_max {
        return Some(f64::from(percent));
    }
    let range = work.flexible_reps?;
    let hardest_reps = (range.min() + range.max()) / 2 + REPS_LEFT;
    (hardest_reps <= MAX_CHOSEN_REPS).then(|| hardest_percent(hardest_reps))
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
    fn the_weeks_settings_choose_the_reps() {
        let reps = |intensity| {
            VOLUMES.map(|volume| {
                let work = with_top_set(intensity, volume, None, None);
                work.top_set.map(|top_set| top_set.reps)
            })
        };
        assert_eq!(reps(Intensity::HeavyPlus), [Some(1); 3]);
        assert_eq!(reps(Intensity::Heavy), [Some(1); 3]);
        for intensity in [Intensity::ModeratePlus, Intensity::Moderate] {
            assert_eq!(reps(intensity), [Some(3), Some(3), Some(5)]);
        }
        for intensity in [Intensity::LightPlus, Intensity::Light] {
            assert_eq!(reps(intensity), [None; 3]);
        }
    }

    #[test]
    fn the_week_sets_the_drop_to_the_backoff_sets() {
        let work = with_top_set(Intensity::Heavy, Volume::Medium, None, None);
        let top_set = TopSet {
            reps: 1,
            rpe: 8,
            percent_of_one_rep_max: 93,
            backoff_drop_percent: Some(10),
        };
        assert_eq!(work.top_set, Some(top_set));
        assert_eq!(
            (work.sets, work.reps, work.percent_of_one_rep_max),
            (4, Some(3), Some(84))
        );

        // Long sets get a drop, but still no percentage of the 1RM.
        let work = with_top_set(Intensity::Moderate, Volume::High, range(1, 12), None);
        let top_set = work.top_set.unwrap();
        assert_eq!((top_set.reps, top_set.backoff_drop_percent), (5, Some(12)));
        assert_eq!((work.sets, work.flexible_reps), (3, range(8, 12)));
        assert_eq!(work.percent_of_one_rep_max, None);
    }

    #[test]
    fn sets_that_are_too_long_get_no_drop() {
        let work = with_top_set(Intensity::Moderate, Volume::High, range(1, 30), None);
        assert_eq!(work.flexible_reps, range(8, 30));
        assert_eq!(work.top_set.unwrap().backoff_drop_percent, None);
    }

    #[test]
    fn longer_top_sets_leave_fewer_backoff_sets() {
        let sets = |intensity, volume| {
            [1, 2, 3, 4, 5].map(|reps| with_top_set(intensity, volume, None, Some(reps)).sets)
        };
        // From 5 x 2, 5 x 3 and 6 x 4 without a top set.
        assert_eq!(sets(Intensity::Heavy, Volume::Low), [4, 4, 3, 3, 2]);
        assert_eq!(sets(Intensity::Heavy, Volume::Medium), [4, 4, 4, 3, 3]);
        assert_eq!(sets(Intensity::Moderate, Volume::High), [5, 5, 5, 5, 4]);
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
            let work = with_top_set(Intensity::Moderate, Volume::High, rep_range, chosen_reps);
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
                    assert!(top_set.backoff_drop_percent.unwrap() >= 5, "{work:?}");
                    assert!(work.percent_of_one_rep_max.unwrap() < top_set.percent_of_one_rep_max);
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
