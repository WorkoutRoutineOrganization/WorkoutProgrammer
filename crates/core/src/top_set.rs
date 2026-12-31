//! Top sets: one heavy set before an exercise's other sets, which then become
//! its lighter backoff sets.
//!
//! A top set of more than [`MAX_HEAVY_REPS`] is a volume top set, for building
//! muscle. The sets after it are volume dropsets, with the same weight and fewer reps.

use serde::{Deserialize, Serialize};

use crate::intensity::{Intensity, MAX_CHOSEN_REPS, Prescription, Volume, hardest_percent};
use crate::rep_range::RepRange;

/// The most reps in a top set.
pub const MAX_TOP_SET_REPS: u8 = MAX_CHOSEN_REPS;

/// The most reps in a heavy top set. Longer ones are volume top sets.
pub const MAX_HEAVY_REPS: u8 = 5;

/// How many more reps should be possible after a heavy top set. Its RPE is ten minus
/// this.
const REPS_LEFT: u8 = 2;

/// How much lighter than the top set backoff sets are at least, in percent.
const MIN_BACKOFF_DROP: f64 = 5.0;

/// How many more reps should be possible after a volume top set, which is close to
/// the most reps possible.
const VOLUME_REPS_LEFT: u8 = 1;

/// The most backoff sets or dropsets that can be chosen for a top set.
pub const MAX_BACKOFF_SETS: u8 = 10;

/// The biggest drop from the top set to its backoff sets that can be chosen, in
/// percent.
pub const MAX_BACKOFF_DROP: u8 = 50;

/// How many more reps should at least be possible after a backoff set with a chosen
/// drop. With none left, the sets after the first couldn't be finished.
const BACKOFF_REPS_LEFT: u8 = 1;

/// The top set to do on one day, and the sets after it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopSetChoice {
    /// The reps in the top set, up to [`MAX_TOP_SET_REPS`]. More than
    /// [`MAX_HEAVY_REPS`] makes it a volume top set, followed by dropsets of fewer
    /// reps. Left out, each week's intensity and volume choose them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u8>,
    /// The number of backoff sets or dropsets after it, up to [`MAX_BACKOFF_SETS`].
    /// Left out, each week's settings choose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backoff_sets: Option<u8>,
    /// The reps in each backoff set, which also set their weight. Left out, they are
    /// the exercise's chosen reps or, without those, up to the week's settings. A
    /// volume top set can't have them, because its dropsets follow from its own reps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backoff_reps: Option<u8>,
    /// How much lighter than the top set the backoff sets are, in percent, up to
    /// [`MAX_BACKOFF_DROP`]. It doesn't change their reps. Left out, the drop is what
    /// takes the top set to the week's percentage for those reps. A volume top set
    /// can't have it, because its dropsets keep the weight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backoff_drop_percent: Option<u8>,
}

impl TopSetChoice {
    /// Whether it is certain to be a volume top set. Auto never gives one.
    pub(crate) fn is_volume(self) -> bool {
        self.reps.is_some_and(|reps| reps > MAX_HEAVY_REPS)
    }
}

/// Whether a week has top sets for the exercises that ask for one.
pub(crate) fn has_top_sets(intensity: Intensity, volume: Volume) -> bool {
    usual_reps(intensity, volume).is_some()
}

/// One set, as heavy as `rpe` allows on the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TopSet {
    pub reps: u8,
    pub rpe: u8,
    /// What a set this hard usually weighs. The RPE decides the real weight.
    pub percent_of_one_rep_max: u8,
    /// How much lighter than the weight actually lifted the backoff sets are, in
    /// percent. It is zero for dropsets, and `None` for sets too long to say.
    pub backoff_drop_percent: Option<u8>,
}

/// The reps in a week's top sets for exercises without chosen ones: singles in heavy
/// weeks, and fives or triples in moderate weeks.
///
/// `None` means the week has no top sets at all. Light weeks stay easy without one,
/// and all sets in Max weeks are already singles heavier than one.
fn usual_reps(intensity: Intensity, volume: Volume) -> Option<u8> {
    match (intensity, volume) {
        (Intensity::HeavyPlus | Intensity::Heavy, _) => Some(1),
        (Intensity::ModeratePlus | Intensity::Moderate, Volume::High) => Some(5),
        (Intensity::ModeratePlus | Intensity::Moderate, _) => Some(3),
        (Intensity::Max | Intensity::LightPlus | Intensity::Light, _) => None,
    }
}

/// Puts a top set before the sets in `work`, which become its backoff sets. In weeks
/// without top sets, `work` stays as it is, whatever is chosen. Chosen backoff reps should already be in `work`.
///
/// The week's usual reps are moved into `rep_range`. Chosen reps should already be
/// within it.
///
/// The top set's reps count toward the exercise's total, so longer top sets leave
/// fewer backoff sets, but at least one. Heavy+ weeks are the exception, because their
/// totals are too small for that. Every top set there counts as a single, and backoff
/// singles with low volume all stay.
///
/// A volume top set replaces `work` with [`volume_sets`] instead. A chosen number of
/// backoff sets is used as it is.
pub(crate) fn add_top_set(
    work: Prescription,
    intensity: Intensity,
    volume: Volume,
    rep_range: Option<RepRange>,
    choice: TopSetChoice,
) -> Prescription {
    let Some(usual_reps) = usual_reps(intensity, volume) else {
        return work;
    };
    let mut reps = choice.reps.unwrap_or(usual_reps);
    if let Some(range) = rep_range {
        reps = reps.clamp(range.min(), range.max());
    }
    if reps > MAX_HEAVY_REPS {
        return volume_sets(volume, reps, choice.backoff_sets);
    }
    let percent = hardest_percent(reps + REPS_LEFT).round();
    let usual_drop = backoff_percent(&work).map(|backoff| {
        (100.0 * (1.0 - backoff / percent))
            .round()
            .max(MIN_BACKOFF_DROP)
    });
    let backoff_drop = choice.backoff_drop_percent.map(f64::from).or(usual_drop);

    let backoff_reps = work
        .reps
        .or(work.flexible_reps.map(RepRange::min))
        .unwrap_or(1);
    let total_reps = u16::from(work.sets) * u16::from(backoff_reps);
    let is_short_week = (intensity, volume) == (Intensity::HeavyPlus, Volume::Low);
    let usual_sets = if is_short_week && backoff_reps == 1 {
        u16::from(work.sets)
    } else {
        let counted_reps = if intensity == Intensity::HeavyPlus {
            1
        } else {
            u16::from(reps)
        };
        total_reps.saturating_sub(counted_reps) / u16::from(backoff_reps)
    };
    let sets = choice.backoff_sets.unwrap_or(usual_sets.max(1) as u8);

    Prescription {
        top_set: Some(TopSet {
            reps,
            rpe: 10 - REPS_LEFT,
            percent_of_one_rep_max: percent as u8,
            backoff_drop_percent: backoff_drop.map(|drop| drop as u8),
        }),
        sets,
        percent_of_one_rep_max: work
            .percent_of_one_rep_max
            .and(backoff_drop)
            .map(|drop| lighter(percent, drop).round() as u8),
        ..work
    }
}

fn lighter(percent: f64, drop: f64) -> f64 {
    percent * (1.0 - drop / 100.0)
}

/// The smallest drop that makes the backoff sets in `work` possible to finish, if
/// theirs is smaller. They need [`BACKOFF_REPS_LEFT`] going by the Max curve. Sets
/// without an exact rep count need it at the bottom of their range.
pub(crate) fn drop_needed(work: &Prescription) -> Option<u8> {
    let top_set = work.top_set?;
    let drop = top_set.backoff_drop_percent?;
    let reps = work.reps.or(work.flexible_reps.map(RepRange::min))?;
    let hardest = hardest_percent(reps + BACKOFF_REPS_LEFT).round();
    let top_percent = f64::from(top_set.percent_of_one_rep_max);
    let needed =
        (0..MAX_BACKOFF_DROP).find(|&drop| lighter(top_percent, drop.into()).round() <= hardest);
    needed.filter(|&needed| needed > drop)
}

/// A volume top set and its dropsets, as in Cody Lefever's General Gainz. The
/// dropsets keep the top set's weight and drop its reps instead.
///
/// Volume alone sets how many to do, unless `chosen_sets` does. That isn't a limit: more are fine if they feel
/// good, which is a sign that the weight can go up soon.
fn volume_sets(volume: Volume, reps: u8, chosen_sets: Option<u8>) -> Prescription {
    let rpe = 10 - VOLUME_REPS_LEFT;
    let percent = hardest_percent(reps + VOLUME_REPS_LEFT).round() as u8;
    let dropset_reps = dropset_reps(reps, f64::from(rpe));
    Prescription {
        top_set: Some(TopSet {
            reps,
            rpe,
            percent_of_one_rep_max: percent,
            backoff_drop_percent: Some(0),
        }),
        sets: chosen_sets.unwrap_or(match volume {
            Volume::Low => 4,
            Volume::Medium => 5,
            Volume::High => 6,
        }),
        reps: Some(dropset_reps),
        flexible_reps: None,
        percent_of_one_rep_max: Some(percent),
    }
}

/// The reps in each dropset after a volume top set of `reps` at `rpe`: from half of
/// them at RPE 10 to two thirds at RPE 8 or less.
pub fn dropset_reps(reps: u8, rpe: f64) -> u8 {
    let reps_left = (10.0 - rpe).clamp(0.0, 2.0);
    let share = 0.5 + reps_left / 12.0;
    let least = reps.div_ceil(2);
    let most = (u16::from(reps) * 2 / 3) as u8;
    ((f64::from(reps) * share).round() as u8).clamp(least, most.max(least))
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
    use std::iter::once;

    use super::*;
    use crate::goal::{Goal, KnownExercise};
    use crate::intensity::prescribe;

    const VOLUMES: [Volume; 3] = [Volume::Low, Volume::Medium, Volume::High];

    const WITHOUT_TOP_SETS: [Intensity; 3] =
        [Intensity::Max, Intensity::LightPlus, Intensity::Light];

    fn range(min: u8, max: u8) -> Option<RepRange> {
        Some(RepRange::new(min, max).unwrap())
    }

    fn reps_only(reps: Option<u8>) -> TopSetChoice {
        TopSetChoice {
            reps,
            ..TopSetChoice::default()
        }
    }

    fn with_top_set(
        intensity: Intensity,
        volume: Volume,
        rep_range: Option<RepRange>,
        chosen_reps: Option<u8>,
    ) -> Prescription {
        let exercise = rep_range.map(|rep_range| KnownExercise {
            goal: Goal::GeneralStrength,
            rep_range,
        });
        let work = prescribe(intensity, volume, exercise, None);
        add_top_set(work, intensity, volume, rep_range, reps_only(chosen_reps))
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
    fn heavy_plus_weeks_keep_their_backoff_sets_after_any_top_set() {
        for reps in once(None).chain((1..=MAX_HEAVY_REPS).map(Some)) {
            let sets = VOLUMES.map(|volume| {
                let work = with_top_set(Intensity::HeavyPlus, volume, None, reps);
                (work.sets, work.reps.unwrap())
            });
            assert_eq!(sets, [(4, 1), (3, 2), (4, 2)], "{reps:?}");
        }
    }

    #[test]
    fn a_top_set_replaces_one_of_a_competition_lifts_triples() {
        let snatch = KnownExercise {
            goal: Goal::Competition,
            rep_range: RepRange::new(1, 3).unwrap(),
        };
        let sets = VOLUMES.map(|volume| {
            let work = prescribe(Intensity::Moderate, volume, Some(snatch), None);
            let rep_range = Some(snatch.rep_range);
            add_top_set(
                work,
                Intensity::Moderate,
                volume,
                rep_range,
                TopSetChoice::default(),
            )
            .sets
        });
        assert_eq!(sets, [3, 4, 5]);
    }

    #[test]
    fn a_single_set_stays_as_a_backoff_set() {
        let work = prescribe(Intensity::HeavyPlus, Volume::Low, None, Some(12));
        assert_eq!(work.sets, 1);
        let work = add_top_set(
            work,
            Intensity::HeavyPlus,
            Volume::Low,
            None,
            TopSetChoice::default(),
        );
        assert_eq!((work.sets, work.reps), (1, Some(12)));
    }

    #[test]
    fn top_sets_stay_within_the_exercises_reps() {
        let reps = |rep_range, chosen_reps| {
            let work = with_top_set(Intensity::Moderate, Volume::High, rep_range, chosen_reps);
            work.top_set.unwrap().reps
        };
        assert_eq!(reps(range(1, 3), None), 3);
        assert_eq!(reps(range(4, 8), None), 5);
        assert_eq!(reps(range(1, 12), Some(2)), 2);
    }

    #[test]
    fn dropsets_keep_the_weight_and_drop_the_reps() {
        let schemes = [6, 8, 10, 12].map(|reps| {
            let work = with_top_set(Intensity::Moderate, Volume::High, range(1, 12), Some(reps));
            let top_set = work.top_set.unwrap();
            assert_eq!((top_set.reps, top_set.rpe), (reps, 9));
            assert_eq!(top_set.backoff_drop_percent, Some(0));
            assert_eq!(
                work.percent_of_one_rep_max,
                Some(top_set.percent_of_one_rep_max)
            );
            assert_eq!(work.flexible_reps, None);
            (
                top_set.percent_of_one_rep_max,
                work.sets,
                work.reps.unwrap(),
            )
        });
        assert_eq!(schemes, [(84, 6, 4), (80, 6, 5), (76, 6, 6), (72, 6, 7)]);
    }

    #[test]
    fn volume_alone_sets_the_number_of_dropsets() {
        for intensity in Intensity::ALL {
            if WITHOUT_TOP_SETS.contains(&intensity) {
                continue;
            }
            for reps in 6..=MAX_TOP_SET_REPS {
                let sets =
                    VOLUMES.map(|volume| with_top_set(intensity, volume, None, Some(reps)).sets);
                assert_eq!(sets, [4, 5, 6], "{intensity:?} at {reps}");
            }
        }
    }

    #[test]
    fn harder_top_sets_have_shorter_dropsets() {
        let reps = |done| [7.0, 8.0, 9.0, 10.0].map(|rpe| dropset_reps(done, rpe));
        assert_eq!(reps(6), [4, 4, 4, 3]);
        assert_eq!(reps(8), [5, 5, 5, 4]);
        assert_eq!(reps(10), [6, 6, 6, 5]);
        assert_eq!(reps(12), [8, 8, 7, 6]);
        for done in 1..=100 {
            for half_steps in 2..=20 {
                let reps = dropset_reps(done, f64::from(half_steps) / 2.0);
                assert!(reps >= done.div_ceil(2) && reps <= done, "{done}: {reps}");
            }
        }
    }

    #[test]
    fn backoff_sets_are_always_lighter() {
        for intensity in Intensity::ALL {
            for volume in VOLUMES {
                for reps in 1..=MAX_HEAVY_REPS {
                    let work = with_top_set(intensity, volume, None, Some(reps));
                    let Some(top_set) = work.top_set else {
                        assert!(WITHOUT_TOP_SETS.contains(&intensity));
                        continue;
                    };
                    assert!(top_set.backoff_drop_percent.unwrap() >= 5, "{work:?}");
                    assert!(work.percent_of_one_rep_max.unwrap() < top_set.percent_of_one_rep_max);
                }
            }
        }
    }

    #[test]
    fn chosen_backoff_sets_change_only_their_number() {
        let (intensity, volume) = (Intensity::Moderate, Volume::High);
        let work = prescribe(intensity, volume, None, None);
        for reps in [Some(1), Some(5), Some(8), None] {
            let usual = add_top_set(work, intensity, volume, None, reps_only(reps));
            for sets in [1, MAX_BACKOFF_SETS] {
                let choice = TopSetChoice {
                    reps,
                    backoff_sets: Some(sets),
                    ..TopSetChoice::default()
                };
                let chosen = add_top_set(work, intensity, volume, None, choice);
                assert_eq!(chosen, Prescription { sets, ..usual });
            }
        }
    }

    #[test]
    fn a_chosen_drop_changes_only_the_weight() {
        let work = with_top_set(Intensity::Moderate, Volume::Medium, None, Some(5));
        let with_drop = |drop| {
            let choice = TopSetChoice {
                backoff_drop_percent: Some(drop),
                ..reps_only(Some(5))
            };
            let (intensity, volume) = (Intensity::Moderate, Volume::Medium);
            add_top_set(
                prescribe(intensity, volume, None, None),
                intensity,
                volume,
                None,
                choice,
            )
        };
        for (drop, percent) in [(0, 84), (5, 80), (50, 42)] {
            let chosen = with_drop(drop);
            assert_eq!(chosen.top_set.unwrap().backoff_drop_percent, Some(drop));
            assert_eq!(chosen.percent_of_one_rep_max, Some(percent));
            assert_eq!((chosen.sets, chosen.reps), (work.sets, work.reps));
        }
    }

    #[test]
    fn backoff_sets_need_a_rep_left() {
        let needed = |top_reps, backoff_reps, drop| {
            let work = prescribe(
                Intensity::Moderate,
                Volume::Medium,
                None,
                Some(backoff_reps),
            );
            let choice = TopSetChoice {
                backoff_drop_percent: Some(drop),
                ..reps_only(Some(top_reps))
            };
            let (intensity, volume) = (Intensity::Moderate, Volume::Medium);
            drop_needed(&add_top_set(work, intensity, volume, None, choice))
        };
        // As many reps as the top set, or one more, are fine at the same weight.
        for reps in 1..=MAX_HEAVY_REPS {
            assert_eq!(needed(reps, reps, 0), None);
            assert_eq!(needed(reps, reps + 1, 0), None);
            for backoff_reps in reps + 2..=MAX_CHOSEN_REPS {
                let drop = needed(reps, backoff_reps, 0).unwrap();
                assert_eq!(needed(reps, backoff_reps, drop - 1), Some(drop));
                assert_eq!(needed(reps, backoff_reps, drop), None);
            }
        }
        assert_eq!(needed(1, 5, 5), Some(7));
    }

    #[test]
    fn light_and_max_weeks_have_no_top_set() {
        for intensity in WITHOUT_TOP_SETS {
            for volume in VOLUMES {
                for reps in [None, Some(5), Some(8)] {
                    assert_eq!(
                        with_top_set(intensity, volume, None, reps),
                        prescribe(intensity, volume, None, None)
                    );
                }
            }
        }
    }
}
